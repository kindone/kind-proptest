//! Procedural macros for `kind-proptest`. Re-exported from the main crate as
//! `kind_proptest::Arbitrary`.
//!
//! `#[derive(Arbitrary)]` implements `kind_proptest::arbitrary::Arbitrary`:
//!
//!  * **structs** — generate each field with its own `Arbitrary` generator and
//!    compose them with `tuple(...).map(...)` (so the value shrinks field by
//!    field);
//!  * **enums** — one generator per variant. A *non-recursive* enum combines
//!    its variants with `one_of` (uniform choice, shrinks within the chosen
//!    variant). A *recursive* enum — one with a variant whose field mentions
//!    the type — is split into non-recursive base cases and recursive cases and
//!    built with `recursive`: generation is depth-bounded (so it always
//!    terminates) and shrinking can collapse a value toward a base case. A
//!    recursive enum needs at least one base case, else it is a compile error.
//!    (A branch-heavy recursive variant such as `Vec<Self>` can still generate
//!    large values up to the depth limit.)
//!
//! A field (in a struct or an enum variant) controls how it is produced:
//!
//!  * `#[proptest(gen = EXPR)]` — generate it with a custom `Gen` for the
//!    field's type (e.g. `#[proptest(gen = int_range(1, 10))]`); it shrinks
//!    like any other field.
//!  * `#[proptest(default)]` / `#[proptest(default = EXPR)]` — pin it to a
//!    constant (`Default::default()`, or `EXPR`). A pinned field is never
//!    generated and never shrunk, needs no `Arbitrary` impl, and does not count
//!    toward the 6-field tuple limit. The two are mutually exclusive: a field
//!    is either generated or pinned.
//!
//! An enum variant may set its relative selection frequency with
//! `#[proptest(weight = N)]` (default `1`); a `0` weight is never generated.
//! Weights apply to recursive enums too (a heavier recursive variant yields
//! larger values, up to the size budget).
//!
//! For a generic type, `Arbitrary + Clone` is bound only on the type
//! parameters that a *generated* field uses; a parameter that appears solely in
//! pinned fields (e.g. `PhantomData<T>`) gets just a `'static` bound, so it can
//! be instantiated with types that are not `Arbitrary`.
//!
//! Generated code refers to the support crate as `::kind_proptest`, so the
//! crate must be in scope under that name.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{
    parse::{Parse, ParseStream},
    parse_macro_input, parse_quote,
    punctuated::Punctuated,
    Data, DeriveInput, Expr, Fields, GenericParam, Ident, Index, ItemFn, Token, Type,
};

#[proc_macro_derive(Arbitrary, attributes(proptest))]
pub fn derive_arbitrary(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = input.ident.clone();

    let body = match &input.data {
        Data::Struct(s) => {
            let ctor = quote! { #name };
            fields_gen(&ctor, &s.fields)
        }
        Data::Enum(e) => {
            if e.variants.is_empty() {
                return err(
                    &name,
                    "derive(Arbitrary) cannot generate a value for an empty enum",
                );
            }
            // Split variants by whether any field refers back to the enum. A
            // recursive enum is built with `recursive` (depth-bounded generation
            // + collapse-to-base shrinking); a plain one with `one_of` (or
            // `one_of_weighted` when `#[proptest(weight = N)]` is used).
            let mut base = Vec::new();
            let mut base_weights: Vec<u64> = Vec::new();
            let mut rec = Vec::new();
            let mut rec_weights: Vec<u64> = Vec::new();
            let mut any_weight = false;
            for v in &e.variants {
                let weight = match variant_weight(v) {
                    Ok(w) => {
                        any_weight |= w.is_some();
                        w.unwrap_or(1)
                    }
                    Err(e) => return e.to_compile_error().into(),
                };
                let vident = &v.ident;
                let ctor = quote! { #name::#vident };
                let g = fields_gen(&ctor, &v.fields);
                if variant_is_recursive(v, &name) {
                    // `lazy` defers building the self-referential generator to
                    // generation time, so construction of `arbitrary()` does
                    // not recurse forever.
                    rec.push(quote! { ::kind_proptest::gen::lazy(|| #g) });
                    rec_weights.push(weight);
                } else {
                    base.push(g);
                    base_weights.push(weight);
                }
            }
            if rec.is_empty() {
                if any_weight {
                    if base_weights.iter().all(|w| *w == 0) {
                        return err(&name, "derive(Arbitrary): all variant weights are zero");
                    }
                    let total: u64 = base_weights.iter().sum();
                    let items = base.iter().zip(&base_weights).map(|(g, w)| {
                        let p = *w as f64 / total as f64;
                        quote! { ::kind_proptest::gen::weighted(#g, #p) }
                    });
                    quote! { ::kind_proptest::gen::one_of_weighted(::std::vec![ #(#items),* ]) }
                } else {
                    quote! { ::kind_proptest::gen::one_of(::std::vec![ #(#base),* ]) }
                }
            } else if base.is_empty() {
                return err(
                    &name,
                    "derive(Arbitrary) cannot generate a recursive enum with no base \
                     (non-recursive) variant: generation would never terminate",
                );
            } else if base_weights.iter().all(|w| *w == 0) {
                return err(
                    &name,
                    "derive(Arbitrary): a recursive enum needs a base variant with non-zero \
                     weight to terminate",
                );
            } else {
                let base_items = base
                    .iter()
                    .zip(&base_weights)
                    .map(|(g, w)| quote! { (#w, #g) });
                let rec_items = rec
                    .iter()
                    .zip(&rec_weights)
                    .map(|(g, w)| quote! { (#w, #g) });
                quote! {
                    ::kind_proptest::gen::recursive(
                        ::std::vec![ #(#base_items),* ],
                        ::std::vec![ #(#rec_items),* ],
                    )
                }
            }
        }
        Data::Union(_) => return err(&name, "derive(Arbitrary) does not support unions"),
    };

    // Bound `Arbitrary + Clone` only on type parameters that a *generated*
    // field actually uses. A parameter that appears solely in pinned
    // (`#[proptest(default)]`) fields — e.g. `PhantomData<T>` — gets no bound,
    // since nothing calls `T::arbitrary()` or clones a `T`.
    let gen_types = generated_field_types(&input.data);
    let mut generics = input.generics.clone();
    for p in &mut generics.params {
        if let GenericParam::Type(tp) = p {
            if gen_types.iter().any(|t| type_mentions(t, &tp.ident)) {
                tp.bounds
                    .push(parse_quote!(::kind_proptest::arbitrary::Arbitrary));
                tp.bounds.push(parse_quote!(::core::clone::Clone));
            } else {
                // Still required for `Self: 'static` (the return type is
                // `BoxGen<Self>`), but no Arbitrary/Clone when only pinned.
                tp.bounds.push(parse_quote!('static));
            }
        }
    }
    let (impl_g, ty_g, where_g) = generics.split_for_impl();

    quote! {
        impl #impl_g ::kind_proptest::arbitrary::Arbitrary for #name #ty_g #where_g {
            fn arbitrary() -> ::kind_proptest::gen::BoxGen<Self> {
                #body
            }
        }
    }
    .into()
}

/// The types of every field that is actually generated (i.e. not pinned with
/// `#[proptest(default)]`), across a struct or all of an enum's variants. Used
/// to decide which generic parameters need an `Arbitrary + Clone` bound. A
/// field whose attribute fails to parse is treated as generated (conservative:
/// keep its bound; the real error surfaces from the body).
fn generated_field_types(data: &Data) -> Vec<Type> {
    let mut out = Vec::new();
    let mut collect = |fields: &Fields| {
        for f in fields {
            if !matches!(field_source(f), Ok(FieldSource::Pinned(_))) {
                out.push(f.ty.clone());
            }
        }
    };
    match data {
        Data::Struct(s) => collect(&s.fields),
        Data::Enum(e) => {
            for v in &e.variants {
                collect(&v.fields);
            }
        }
        Data::Union(_) => {}
    }
    out
}

/// How a field gets its value.
enum FieldSource {
    /// `<FieldTy as Arbitrary>::arbitrary()` — the default.
    Arbitrary,
    /// `#[proptest(gen = EXPR)]` — generate with a custom `Gen`.
    Gen(syn::Expr),
    /// `#[proptest(default)]` / `#[proptest(default = EXPR)]` — a constant that
    /// is never generated and never shrunk. `None` means `Default::default()`.
    Pinned(Option<syn::Expr>),
}

/// The generator for one struct or enum variant, constructing it with `ctor`
/// (e.g. `Point` or `List::Cons`).
///
/// `#[proptest(gen = EXPR)]` fields are generated with a custom `Gen`;
/// `#[proptest(default[= EXPR])]` fields are pinned constants that drop out of
/// the generator (so they are not generated, not shrunk, and need no
/// `Arbitrary` impl); every other field uses its `Arbitrary` generator. Only
/// generated fields count toward the 6-field tuple limit. Returns a compile
/// error token stream on a malformed or conflicting attribute.
fn fields_gen(ctor: &TokenStream2, fields: &Fields) -> TokenStream2 {
    let sources: Vec<FieldSource> = match fields
        .iter()
        .map(field_source)
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(v) => v,
        Err(e) => return e.to_compile_error(),
    };

    // Generated fields form the tuple; pinned fields are inlined constants.
    let gen_count = sources
        .iter()
        .filter(|s| !matches!(s, FieldSource::Pinned(_)))
        .count();
    if gen_count > 6 {
        return syn::Error::new(
            proc_macro2::Span::call_site(),
            "derive(Arbitrary) supports at most 6 generated fields; pin some with \
             #[proptest(default)], write the generator by hand, or split the type",
        )
        .to_compile_error();
    }

    // Value expression for each field, in declaration order. Generated fields
    // read from the tuple slot they occupy (`__v` when there is only one);
    // pinned fields inline their constant.
    let mut gens: Vec<TokenStream2> = Vec::new();
    let mut vals: Vec<TokenStream2> = Vec::new();
    for (field, source) in fields.iter().zip(&sources) {
        match source {
            FieldSource::Pinned(None) => vals.push(quote! { ::core::default::Default::default() }),
            FieldSource::Pinned(Some(expr)) => vals.push(quote! { #expr }),
            FieldSource::Gen(expr) => {
                vals.push(slot_val(gen_count, gens.len()));
                gens.push(quote! { #expr });
            }
            FieldSource::Arbitrary => {
                let ty = &field.ty;
                vals.push(slot_val(gen_count, gens.len()));
                gens.push(quote! { <#ty as ::kind_proptest::arbitrary::Arbitrary>::arbitrary() });
            }
        }
    }
    let built = build_ctor(ctor, fields, &vals);

    match gen_count {
        0 => quote! { ::kind_proptest::gen::just(#built) },
        1 => {
            let g0 = &gens[0];
            quote! {{
                use ::kind_proptest::gen::Gen as _;
                (#g0).map(|__v| #built)
            }}
        }
        _ => quote! {{
            use ::kind_proptest::gen::Gen as _;
            ::kind_proptest::gen::tuple(( #(#gens),* )).map(|__t| #built)
        }},
    }
}

/// The value expression for a generated field occupying tuple slot `slot` of
/// `gen_count` generated fields.
fn slot_val(gen_count: usize, slot: usize) -> TokenStream2 {
    if gen_count == 1 {
        quote! { ::core::clone::Clone::clone(__v) }
    } else {
        let idx = Index::from(slot);
        quote! { ::core::clone::Clone::clone(&__t.#idx) }
    }
}

/// Parses the `#[proptest(...)]` attributes on a field into its [`FieldSource`].
/// Errors on an unknown key, a malformed value, or `gen` and `default` together.
fn field_source(field: &syn::Field) -> syn::Result<FieldSource> {
    let mut gen_expr: Option<syn::Expr> = None;
    let mut pinned: Option<Option<syn::Expr>> = None;
    for attr in &field.attrs {
        if !attr.path().is_ident("proptest") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("gen") {
                gen_expr = Some(meta.value()?.parse::<syn::Expr>()?);
                Ok(())
            } else if meta.path.is_ident("default") {
                // `default` (flag) or `default = EXPR`.
                pinned = Some(if meta.input.peek(syn::Token![=]) {
                    Some(meta.value()?.parse::<syn::Expr>()?)
                } else {
                    None
                });
                Ok(())
            } else {
                Err(meta.error(
                    "unknown proptest field attribute (expected `gen = ...` or `default[= ...]`)",
                ))
            }
        })?;
    }
    match (gen_expr, pinned) {
        (Some(_), Some(_)) => Err(syn::Error::new_spanned(
            field,
            "#[proptest(gen = ...)] and #[proptest(default ...)] are mutually exclusive: a field \
             is either generated or pinned",
        )),
        (Some(g), None) => Ok(FieldSource::Gen(g)),
        (None, Some(p)) => Ok(FieldSource::Pinned(p)),
        (None, None) => Ok(FieldSource::Arbitrary),
    }
}

/// Builds `Ctor { .. }` / `Ctor(..)` / `Ctor` from field value expressions.
fn build_ctor(ctor: &TokenStream2, fields: &Fields, vals: &[TokenStream2]) -> TokenStream2 {
    match fields {
        Fields::Named(f) => {
            let idents = f.named.iter().map(|f| f.ident.as_ref().unwrap());
            quote! { #ctor { #( #idents: #vals ),* } }
        }
        Fields::Unnamed(_) => quote! { #ctor ( #( #vals ),* ) },
        Fields::Unit => quote! { #ctor },
    }
}

/// Whether any field of `variant` refers back to the enum named `name`
/// (directly or through a wrapper like `Box<_>` / `Vec<_>`). A syntactic,
/// whole-identifier scan of each field type's tokens — enough to tell a
/// self-referential variant (needs lazy + depth-bounded generation) from a
/// base case.
fn variant_is_recursive(variant: &syn::Variant, name: &Ident) -> bool {
    variant.fields.iter().any(|f| type_mentions(&f.ty, name))
}

/// Parses `#[proptest(weight = N)]` on a variant (a non-negative integer,
/// relative to the other variants' weights). Errors on an unknown key.
fn variant_weight(variant: &syn::Variant) -> syn::Result<Option<u64>> {
    let mut weight = None;
    for attr in &variant.attrs {
        if !attr.path().is_ident("proptest") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("weight") {
                let lit: syn::LitInt = meta.value()?.parse()?;
                weight = Some(lit.base10_parse::<u64>()?);
                Ok(())
            } else {
                Err(meta.error("unknown proptest variant attribute (expected `weight = N`)"))
            }
        })?;
    }
    Ok(weight)
}

fn type_mentions(ty: &Type, name: &Ident) -> bool {
    tokens_mention(quote! { #ty }, name)
}

fn tokens_mention(ts: TokenStream2, name: &Ident) -> bool {
    use proc_macro2::TokenTree;
    ts.into_iter().any(|tt| match tt {
        TokenTree::Ident(id) => &id == name,
        TokenTree::Group(g) => tokens_mention(g.stream(), name),
        _ => false,
    })
}

fn err(at: &Ident, msg: &str) -> TokenStream {
    syn::Error::new_spanned(at, msg).to_compile_error().into()
}

// ---------------------------------------------------------------------------
// Attribute macros: `#[for_all]` and `#[matrix_of]`
//
// Both take a comma-separated list of `name in <expr>` bindings in the
// attribute and an empty-parameter function whose body is the property. The
// binding names are injected into the body as owned, by-value locals (cloned
// out of the reference the runner passes), so a body reads exactly as if the
// names were ordinary function parameters.
//
//   #[for_all(x in int_range(0, 1000), y in integral::<i32>())]
//   fn commutes() { assert_eq!(x + y, y + x); }
//
//   #[matrix_of(x in [0, i32::MIN, i32::MAX], y in [0, 1, -1])]
//   fn commutes_on_corners() { assert_eq!(x.wrapping_add(y), y.wrapping_add(x)); }
//
// `#[for_all]` expands to `kind_proptest::for_all(tuple((gx, gy)), closure)`;
// `#[matrix_of]` to `Property::new().examples(product!(lx, ly), closure)`. A
// single binding skips the tuple/product wrapping. The two share one expander
// (`expand`) and differ only in how the right-hand sides are wired to a runner.
//
// Naming convention: an attribute reuses its functional/bang name; when that
// name is already a bang macro (so the macro-namespace slot is taken), the
// attribute keeps the same root and appends `_of`. Hence the matrix runner's
// attribute is `#[matrix_of]` — `#[matrix]` would clash with the `matrix!` bang
// macro. `#[for_all]` needs no suffix: the `for_all` of the same name is a
// function (value namespace), so the macro slot was free.
// ---------------------------------------------------------------------------

/// One `name in <expr>` binding from a `#[for_all]` / `#[matrix_of]` attribute.
struct Binding {
    name: Ident,
    _in: Token![in],
    expr: Expr,
}

impl Parse for Binding {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        Ok(Binding {
            name: input.parse()?,
            _in: input.parse()?,
            expr: input.parse()?,
        })
    }
}

/// The full `name in …, name in …` binding list.
struct Bindings {
    items: Punctuated<Binding, Token![,]>,
}

impl Parse for Bindings {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        Ok(Bindings {
            items: Punctuated::parse_terminated(input)?,
        })
    }
}

enum Mode {
    ForAll,
    Matrix,
}

/// Runs the bound property over random inputs: each `name in <generator>`
/// supplies one generator, combined into a `tuple(..)` for two or more. The
/// annotated function must have an empty parameter list; declare inputs in the
/// attribute. The body may end in `()`, a `bool`, or a `Result<(), E>`, and may
/// assert with ordinary `assert!` / `assert_eq!` (a panic is caught and
/// shrunk). Component types must be `Clone` (generated values generally are).
///
/// ```ignore
/// #[for_all(x in int_range(0, 1000), y in integral::<i32>())]
/// fn add_commutes() {
///     assert_eq!(x + y, y + x);
/// }
/// ```
#[proc_macro_attribute]
pub fn for_all(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand(attr, item, Mode::ForAll)
}

/// Runs the bound property against the Cartesian product of explicit value
/// lists: each `name in [list]` supplies one dimension, exactly as the
/// [`matrix!`](../kind_proptest/macro.matrix.html) bang form does. Deterministic
/// and exhaustive over the grid, with no generation or shrinking — the
/// table-driven complement to [`macro@for_all`]. The same empty-parameter /
/// injected-names / `Clone` rules apply.
///
/// This is the attribute form of [`matrix!`](../kind_proptest/macro.matrix.html).
/// It keeps the `matrix` root and appends `_of` (reading "the matrix *of* these
/// axes") because `#[matrix]` would clash with the `matrix!` bang macro in the
/// macro namespace.
///
/// ```ignore
/// #[matrix_of(x in [0, i32::MIN, i32::MAX], y in [0, 1, -1])]
/// fn add_commutes_on_corners() {
///     assert_eq!(x.wrapping_add(y), y.wrapping_add(x));
/// }
/// ```
#[proc_macro_attribute]
pub fn matrix_of(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand(attr, item, Mode::Matrix)
}

fn expand(attr: TokenStream, item: TokenStream, mode: Mode) -> TokenStream {
    let bindings = match syn::parse::<Bindings>(attr) {
        Ok(b) => b,
        Err(e) => return e.to_compile_error().into(),
    };
    let func = match syn::parse::<ItemFn>(item) {
        Ok(f) => f,
        Err(e) => return e.to_compile_error().into(),
    };

    let binds: Vec<&Binding> = bindings.items.iter().collect();
    if binds.is_empty() {
        return err(
            &func.sig.ident,
            "expected at least one `name in <generator-or-list>` binding in the attribute",
        );
    }
    if !func.sig.inputs.is_empty() {
        return syn::Error::new_spanned(
            &func.sig.inputs,
            "leave the parameter list empty; declare inputs in the attribute as `name in <generator-or-list>`",
        )
        .to_compile_error()
        .into();
    }

    let names: Vec<&Ident> = binds.iter().map(|b| &b.name).collect();
    let exprs: Vec<&Expr> = binds.iter().map(|b| &b.expr).collect();
    let n = binds.len();

    // Bind each name to an owned value cloned out of the reference the runner
    // passes. One binding gets the value directly; several destructure a tuple.
    let bind_names = if n == 1 {
        let nm = names[0];
        quote! { let #nm = ::core::clone::Clone::clone(__values); }
    } else {
        let lets = (0..n).map(|i| {
            let nm = names[i];
            let idx = Index::from(i);
            quote! { let #nm = ::core::clone::Clone::clone(&__values.#idx); }
        });
        quote! { #(#lets)* }
    };

    let body = &func.block;
    let closure = quote! {
        |__values| {
            #bind_names
            #body
        }
    };

    let runner = match mode {
        Mode::ForAll if n == 1 => {
            let g = exprs[0];
            quote! { ::kind_proptest::for_all(#g, #closure); }
        }
        Mode::ForAll => {
            quote! {
                ::kind_proptest::for_all(
                    ::kind_proptest::gen::tuple((#(#exprs),*)),
                    #closure,
                );
            }
        }
        Mode::Matrix => {
            quote! {
                ::kind_proptest::Property::new()
                    .examples(::kind_proptest::product!(#(#exprs),*), #closure);
            }
        }
    };

    let attrs = &func.attrs;
    let vis = &func.vis;
    let name = &func.sig.ident;
    quote! {
        #[test]
        #(#attrs)*
        #vis fn #name() {
            #runner
        }
    }
    .into()
}
