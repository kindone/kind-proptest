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
//! A field (in a struct or an enum variant) may override its generator with
//! `#[proptest(gen = EXPR)]`, where `EXPR` is any `Gen` for the field's type
//! (e.g. `#[proptest(gen = int_range(1, 10))]`). The override participates in
//! shrinking like any other field.
//!
//! An enum variant may set its relative selection frequency with
//! `#[proptest(weight = N)]` (default `1`); a `0` weight is never generated.
//! Weights are not yet supported on recursive enums.
//!
//! Generated code refers to the support crate as `::kind_proptest`, so the
//! crate must be in scope under that name.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{parse_macro_input, parse_quote, Data, DeriveInput, Fields, GenericParam, Ident, Index, Type};

#[proc_macro_derive(Arbitrary, attributes(proptest))]
pub fn derive_arbitrary(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = input.ident.clone();

    let body = match &input.data {
        Data::Struct(s) => {
            if let Some(e) = too_many_fields(&name, &s.fields) {
                return e;
            }
            let ctor = quote! { #name };
            fields_gen(&ctor, &s.fields)
        }
        Data::Enum(e) => {
            if e.variants.is_empty() {
                return err(&name, "derive(Arbitrary) cannot generate a value for an empty enum");
            }
            // Split variants by whether any field refers back to the enum. A
            // recursive enum is built with `recursive` (depth-bounded generation
            // + collapse-to-base shrinking); a plain one with `one_of` (or
            // `one_of_weighted` when `#[proptest(weight = N)]` is used).
            let mut base = Vec::new();
            let mut base_weights: Vec<u64> = Vec::new();
            let mut rec = Vec::new();
            let mut any_recursive = false;
            let mut any_weight = false;
            for v in &e.variants {
                if let Some(e) = too_many_fields(&v.ident, &v.fields) {
                    return e;
                }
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
                    any_recursive = true;
                    // `lazy` defers building the self-referential generator to
                    // generation time, so construction of `arbitrary()` does
                    // not recurse forever.
                    rec.push(quote! { ::kind_proptest::gen::lazy(|| #g) });
                } else {
                    base.push(g);
                    base_weights.push(weight);
                }
            }
            if any_recursive && any_weight {
                return err(
                    &name,
                    "derive(Arbitrary) does not support `#[proptest(weight = ...)]` on a \
                     recursive enum yet",
                );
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
            } else {
                quote! {
                    ::kind_proptest::gen::recursive(
                        ::std::vec![ #(#base),* ],
                        ::std::vec![ #(#rec),* ],
                    )
                }
            }
        }
        Data::Union(_) => return err(&name, "derive(Arbitrary) does not support unions"),
    };

    // Add `Arbitrary + Clone` to every type parameter.
    let mut generics = input.generics.clone();
    for p in &mut generics.params {
        if let GenericParam::Type(tp) = p {
            tp.bounds.push(parse_quote!(::kind_proptest::arbitrary::Arbitrary));
            tp.bounds.push(parse_quote!(::core::clone::Clone));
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

fn too_many_fields(at: &Ident, fields: &Fields) -> Option<TokenStream> {
    (fields.len() > 6).then(|| {
        err(
            at,
            "derive(Arbitrary) supports at most 6 fields; write the generator by \
             hand with tuple/map, or split the type",
        )
    })
}

/// The generator for one struct or enum variant, constructing it with
/// `ctor` (e.g. `Point` or `List::Cons`). Each field uses its
/// `#[proptest(gen = ...)]` override if present, otherwise its `Arbitrary`
/// generator. Returns a compile error token stream on a malformed attribute.
fn fields_gen(ctor: &TokenStream2, fields: &Fields) -> TokenStream2 {
    let n = fields.len();

    // Per-field generator expression: the override, or `<Ty>::arbitrary()`.
    let field_gens: Vec<TokenStream2> = match fields
        .iter()
        .map(field_generator)
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(v) => v,
        Err(e) => return e.to_compile_error(),
    };

    // Per-field value expressions: the map closure binds `__v` for one field or
    // `__t` (a reference to the generated tuple) for several.
    let vals: Vec<TokenStream2> = match n {
        0 => vec![],
        1 => vec![quote! { ::core::clone::Clone::clone(__v) }],
        _ => (0..n)
            .map(|i| {
                let idx = Index::from(i);
                quote! { ::core::clone::Clone::clone(&__t.#idx) }
            })
            .collect(),
    };
    let built = build_ctor(ctor, fields, &vals);

    match n {
        0 => quote! { ::kind_proptest::gen::just(#built) },
        1 => {
            let g0 = &field_gens[0];
            quote! {{
                use ::kind_proptest::gen::Gen as _;
                (#g0).map(|__v| #built)
            }}
        }
        _ => quote! {{
            use ::kind_proptest::gen::Gen as _;
            ::kind_proptest::gen::tuple(( #(#field_gens),* )).map(|__t| #built)
        }},
    }
}

/// The generator expression for one field: a `#[proptest(gen = EXPR)]` override
/// if present, otherwise `<FieldTy as Arbitrary>::arbitrary()`.
fn field_generator(field: &syn::Field) -> syn::Result<TokenStream2> {
    if let Some(expr) = field_gen_override(field)? {
        Ok(quote! { #expr })
    } else {
        let ty = &field.ty;
        Ok(quote! { <#ty as ::kind_proptest::arbitrary::Arbitrary>::arbitrary() })
    }
}

/// Parses `#[proptest(gen = EXPR)]` on a field, returning the override
/// expression. Errors on an unknown key or malformed attribute.
fn field_gen_override(field: &syn::Field) -> syn::Result<Option<syn::Expr>> {
    let mut found = None;
    for attr in &field.attrs {
        if !attr.path().is_ident("proptest") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("gen") {
                found = Some(meta.value()?.parse::<syn::Expr>()?);
                Ok(())
            } else {
                Err(meta.error("unknown proptest field attribute (expected `gen = ...`)"))
            }
        })?;
    }
    Ok(found)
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
