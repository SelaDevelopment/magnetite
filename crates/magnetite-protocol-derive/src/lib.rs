// Encode and Decode write named fields in order.

use proc_macro::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Expr, Fields, Lit, parse_macro_input};

#[derive(Default)]
struct FieldOpts {
    varint: bool,
    varlong: bool,
    rest: bool,
    local: bool,
    max: Option<usize>,
    list: Option<usize>,
}

fn opts(field: &syn::Field) -> syn::Result<FieldOpts> {
    let mut o = FieldOpts::default();
    for a in field.attrs.iter().filter(|a| a.path().is_ident("mc")) {
        a.parse_nested_meta(|m| {
            if m.path.is_ident("varint") {
                o.varint = true;
            } else if m.path.is_ident("varlong") {
                o.varlong = true;
            } else if m.path.is_ident("rest") {
                o.rest = true;
            } else if m.path.is_ident("local") {
                o.local = true;
            } else if m.path.is_ident("max") {
                o.max = Some(number(&m)?);
            } else if m.path.is_ident("list") {
                o.list = Some(number(&m)?);
            } else {
                return Err(m.error("unknown mc option"));
            }
            Ok(())
        })?;
    }
    let set = [
        o.varint,
        o.varlong,
        o.rest,
        o.local,
        o.max.is_some(),
        o.list.is_some(),
    ];
    if set.into_iter().filter(|&on| on).count() > 1 {
        return Err(syn::Error::new_spanned(
            field,
            "mc options varint, varlong, rest, local, max and list cannot be combined",
        ));
    }
    Ok(o)
}

// The integer literal an option is set to.
fn number(m: &syn::meta::ParseNestedMeta) -> syn::Result<usize> {
    if let Expr::Lit(l) = m.value()?.parse()?
        && let Lit::Int(i) = l.lit
    {
        return i.base10_parse();
    }
    Err(m.error("expected an integer literal"))
}

fn named_fields(input: &DeriveInput) -> syn::Result<Vec<&syn::Field>> {
    match &input.data {
        Data::Struct(s) => match &s.fields {
            Fields::Named(n) => Ok(n.named.iter().collect()),
            Fields::Unit => Ok(vec![]),
            _ => Err(syn::Error::new_spanned(
                &input.ident,
                "Encode and Decode do not support tuple structs",
            )),
        },
        _ => Err(syn::Error::new_spanned(
            &input.ident,
            "Encode and Decode only support structs",
        )),
    }
}

/// Derives Encode.
#[proc_macro_derive(Encode, attributes(mc))]
pub fn derive_encode(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = &input.ident;
    let (ig, tg, wc) = input.generics.split_for_impl();
    let body = named_fields(&input).and_then(|fields| {
        fields
            .into_iter()
            .map(|f| {
                let id = f.ident.as_ref().unwrap();
                let o = opts(f)?;
                Ok(if o.varint {
                    quote! { ::magnetite_protocol::write_varint(w, self.#id); }
                } else if o.varlong {
                    quote! { ::magnetite_protocol::write_varlong(w, self.#id); }
                } else if o.rest {
                    quote! { w.extend_from_slice(&self.#id); }
                } else if o.local {
                    quote! {}
                } else {
                    quote! { ::magnetite_protocol::Encode::encode(&self.#id, w); }
                })
            })
            .collect::<syn::Result<Vec<_>>>()
    });
    let body = match body {
        Ok(b) => b,
        Err(e) => return e.into_compile_error().into(),
    };
    quote! {
        impl #ig ::magnetite_protocol::Encode for #name #tg #wc {
            fn encode(&self, w: &mut ::std::vec::Vec<u8>) { #(#body)* }
        }
    }
    .into()
}

/// Derives Decode.
#[proc_macro_derive(Decode, attributes(mc))]
pub fn derive_decode(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = &input.ident;
    let (ig, tg, wc) = input.generics.split_for_impl();
    let fields = named_fields(&input).and_then(|fields| {
        fields
            .into_iter()
            .map(|f| {
                let id = f.ident.as_ref().unwrap();
                let o = opts(f)?;
                let read = if o.varint {
                    quote! { ::magnetite_protocol::read_varint(r)? }
                } else if o.varlong {
                    quote! { ::magnetite_protocol::read_varlong(r)? }
                } else if o.rest {
                    quote! { { let v = r.to_vec(); *r = &r[r.len()..]; v } }
                } else if o.local {
                    quote! { ::std::default::Default::default() }
                } else if let Some(max) = o.max {
                    quote! { ::magnetite_protocol::read_string(r, #max)? }
                } else if let Some(most) = o.list {
                    quote! { ::magnetite_protocol::read_list(r, #most)? }
                } else {
                    quote! { ::magnetite_protocol::Decode::decode(r)? }
                };
                Ok(quote! { #id: #read })
            })
            .collect::<syn::Result<Vec<_>>>()
    });
    let fields = match fields {
        Ok(f) => f,
        Err(e) => return e.into_compile_error().into(),
    };
    quote! {
        impl #ig ::magnetite_protocol::Decode for #name #tg #wc {
            fn decode(r: &mut &[u8]) -> ::std::result::Result<Self, ::magnetite_protocol::DecodeError> {
                Ok(Self { #(#fields),* })
            }
        }
    }
    .into()
}
