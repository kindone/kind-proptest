//! Procedural macros for `kind-proptest`. Re-exported from the main crate as
//! `kind_proptest::Arbitrary`.
//!
//! `#[derive(Arbitrary)]` implements `kind_proptest::arbitrary::Arbitrary`:
//!
//!  * **structs** — generate each field with its own `Arbitrary` generator and
//!    compose them with `tuple(...).map(...)` (so the value shrinks field by
//!    field);
//!  * **enums** — one generator per variant, combined with `one_of`. Each
//!    variant generator is wrapped in `lazy` so a *recursive* enum does not
//!    recurse forever while the generator is being built (robust size-bounded
//!    recursion is still to come; a branch-heavy recursive enum may generate
//!    large or, in the worst case, non-terminating values for now).
//!
//! Generated code refers to the support crate as `::kind_proptest`, so the
//! crate must be in scope under that name.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{parse_macro_input, parse_quote, Data, DeriveInput, Fields, GenericParam, Ident, Index, Type};

#[proc_macro_derive(Arbitrary)]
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
            let mut variant_gens = Vec::new();
            for v in &e.variants {
                if let Some(e) = too_many_fields(&v.ident, &v.fields) {
                    return e;
                }
                let vident = &v.ident;
                let ctor = quote! { #name::#vident };
                let g = fields_gen(&ctor, &v.fields);
                // `lazy` defers building each variant's generator to generation
                // time, so a self-referential variant does not recurse during
                // construction of `arbitrary()`.
                variant_gens.push(quote! { ::kind_proptest::gen::lazy(|| #g) });
            }
            quote! { ::kind_proptest::gen::one_of(::std::vec![ #(#variant_gens),* ]) }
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
/// `ctor` (e.g. `Point` or `List::Cons`).
fn fields_gen(ctor: &TokenStream2, fields: &Fields) -> TokenStream2 {
    let types: Vec<&Type> = fields.iter().map(|f| &f.ty).collect();
    let n = types.len();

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
            let t0 = types[0];
            quote! {{
                use ::kind_proptest::gen::Gen as _;
                <#t0 as ::kind_proptest::arbitrary::Arbitrary>::arbitrary().map(|__v| #built)
            }}
        }
        _ => {
            let arb = types
                .iter()
                .map(|t| quote! { <#t as ::kind_proptest::arbitrary::Arbitrary>::arbitrary() });
            quote! {{
                use ::kind_proptest::gen::Gen as _;
                ::kind_proptest::gen::tuple(( #(#arb),* )).map(|__t| #built)
            }}
        }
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

fn err(at: &Ident, msg: &str) -> TokenStream {
    syn::Error::new_spanned(at, msg).to_compile_error().into()
}
