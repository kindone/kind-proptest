//! Procedural macros for `kind-proptest`. Re-exported from the main crate as
//! `kind_proptest::Arbitrary`.
//!
//! `#[derive(Arbitrary)]` implements `kind_proptest::arbitrary::Arbitrary` for a
//! struct by generating each field with its own `Arbitrary` generator and
//! composing them with `tuple(...).map(...)` (so the whole value shrinks
//! field-by-field for free). Generated code refers to the support crate as
//! `::kind_proptest`, so the crate must be in scope under that name.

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
            if s.fields.len() > 6 {
                return err(
                    &name,
                    "derive(Arbitrary) supports at most 6 fields per struct; \
                     write the generator by hand with tuple/map, or split the type",
                );
            }
            struct_gen(&name, &s.fields)
        }
        Data::Enum(_) => return err(&name, "derive(Arbitrary) does not support enums yet"),
        Data::Union(_) => return err(&name, "derive(Arbitrary) does not support unions"),
    };

    // Add `Arbitrary + Clone` to every type parameter (fields are cloned out of
    // the generated tuple, and composing needs each field type to be Arbitrary).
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

/// The generator expression for a struct's fields.
fn struct_gen(name: &Ident, fields: &Fields) -> TokenStream2 {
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
    let ctor = build_ctor(name, fields, &vals);

    match n {
        0 => quote! { ::kind_proptest::gen::just(#ctor) },
        1 => {
            let t0 = types[0];
            quote! {{
                use ::kind_proptest::gen::Gen as _;
                <#t0 as ::kind_proptest::arbitrary::Arbitrary>::arbitrary().map(|__v| #ctor)
            }}
        }
        _ => {
            let arb = types
                .iter()
                .map(|t| quote! { <#t as ::kind_proptest::arbitrary::Arbitrary>::arbitrary() });
            quote! {{
                use ::kind_proptest::gen::Gen as _;
                ::kind_proptest::gen::tuple(( #(#arb),* )).map(|__t| #ctor)
            }}
        }
    }
}

/// Builds the `Name { .. }` / `Name(..)` / `Name` constructor from field values.
fn build_ctor(name: &Ident, fields: &Fields, vals: &[TokenStream2]) -> TokenStream2 {
    match fields {
        Fields::Named(f) => {
            let idents = f.named.iter().map(|f| f.ident.as_ref().unwrap());
            quote! { #name { #( #idents: #vals ),* } }
        }
        Fields::Unnamed(_) => quote! { #name ( #( #vals ),* ) },
        Fields::Unit => quote! { #name },
    }
}

fn err(name: &Ident, msg: &str) -> TokenStream {
    syn::Error::new_spanned(name, msg).to_compile_error().into()
}
