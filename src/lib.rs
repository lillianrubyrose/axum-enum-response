//! Easily create `axum::http::Response`'s from Enums!
//!
//! Works with axum 0.7 and 0.8. MSRV: 1.71
//!
//! # Example Usage
//! ```rust
//! #[derive(axum_enum_response::EnumIntoResponse)]
//! enum ErrorResponse {
//!     #[status_code(UNAUTHORIZED)]
//!     Unauthorized, // 401, empty body
//!     #[status_code(OK)]
//!     #[body("hello" => "world")]
//!     Ok, // 200, body = {"hello": "world"}
//!     #[status_code(403)]
//!     #[body("mew")]
//!     Forbidden, // 403, body = {"error": "mew"}
//!     #[status_code(BAD_REQUEST)]
//!     NotUtf8(#[from] std::string::FromUtf8Error), // 400, body = {"error": FromUtf8Error::to_string()}
//!     #[status_code(INTERNAL_SERVER_ERROR)]
//!     #[body("something went wrong")]
//!     #[log]
//!     Io(#[from] std::io::Error), // 500, body = {"error": "something went wrong"}
//!     #[status_code(INTERNAL_SERVER_ERROR)]
//!     InternalServerError(#[key("awwa")] String), // 500, body = {"awwa": STRING}
//! }
//! ```
//!
//! `#[from]` shows the text of the error to whoever made the request. For errors that aren't meant for them, such as those of a
//! database, add a `#[body]`: it replaces the text. `#[log]` tells you instead, with `tracing::error!` and the `Debug` output of the
//! field. It needs `tracing` in your own dependencies.
//!
//! You can also use any struct that implements `serde::Serialize` as a field like this:
//! ```rust
//! #[derive(serde::Serialize)]
//! struct SomeData {
//!     meow: String,
//! }
//!
//! #[derive(axum_enum_response::EnumIntoResponse)]
//! enum ErrorResponse {
//!     #[status_code(BAD_REQUEST)]
//!     BadRequest(SomeData), // 400, body = {"meow": STRING}
//! }
//! ```

#![warn(clippy::pedantic)]

use proc_macro::TokenStream;
use quote::quote;
use syn::{
	parse::{Parse, ParseStream},
	parse_macro_input, Attribute, Data, DeriveInput, Error, Ident, LitInt, LitStr, Meta, Result, Token, Type, Variant,
};

type TokenStream2 = proc_macro2::TokenStream;

#[proc_macro_derive(EnumIntoResponse, attributes(status_code, body, log, key, from))]
pub fn enum_into_response(input: TokenStream) -> TokenStream {
	let input = parse_macro_input!(input as DeriveInput);
	match impl_enum_into_response(input) {
		Ok(tokens) => tokens,
		Err(err) => err.into_compile_error().into(),
	}
}

fn impl_enum_into_response(input: DeriveInput) -> Result<TokenStream> {
	let enum_name = input.ident;
	let Data::Enum(data_enum) = input.data else {
		return Err(Error::new_spanned(
			enum_name,
			"You may only use 'EnumIntoResponse' on enums",
		));
	};
	let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

	let (match_branches, from_impls): (Vec<_>, Vec<_>) = data_enum
		.variants
		.iter()
		.map(|variant| {
			let ident = &variant.ident;
			let field = parse_field_attributes(&variant.fields)?;
			let attributes = parse_attributes(ident, &variant.attrs)?;

			let match_branch = match_branch(&enum_name, variant, field.as_ref(), &attributes)?;
			let from_impl = field.and_then(|field| field.from_ty).map(|ty| {
				quote! {
					impl #impl_generics ::core::convert::From<#ty> for #enum_name #ty_generics #where_clause {
						fn from(value: #ty) -> Self {
							Self::#ident(value)
						}
					}
				}
			});

			Ok((match_branch, from_impl))
		})
		.collect::<Result<Vec<_>>>()?
		.into_iter()
		.unzip();

	let output = quote! {
		impl #impl_generics ::axum::response::IntoResponse for #enum_name #ty_generics #where_clause {
			fn into_response(self) -> ::axum::response::Response {
				match self {
					#( #match_branches )*
				}
			}
		}

		impl #impl_generics ::core::convert::From<#enum_name #ty_generics> for ::axum::response::Response #where_clause {
			fn from(value: #enum_name #ty_generics) -> ::axum::response::Response {
				::axum::response::IntoResponse::into_response(value)
			}
		}

		#( #from_impls )*
	};

	Ok(output.into())
}

/// What a variant answers. A `#[body]` wins over whatever the field holds.
fn match_branch(
	enum_name: &Ident,
	variant: &Variant,
	field: Option<&FieldAttributes>,
	VariantAttributes {
		status_code,
		body,
		is_logged,
	}: &VariantAttributes,
) -> Result<TokenStream2> {
	let ident = &variant.ident;
	let log = is_logged.then(|| {
		let name = format!("{enum_name}::{ident}");
		let error = field.map(|_| quote! { error = ?value, });
		quote! { ::tracing::error!(#error #name); }
	});
	let json = |key: &TokenStream2, value: &TokenStream2| {
		quote! { ::axum::Json(::std::collections::HashMap::from([(#key, #value)])) }
	};
	let error_key = quote! { "error" };
	let fixed = body.as_ref().map(|BodyAttribute { key, value }| {
		let key = key.as_ref().map_or_else(|| error_key.clone(), |key| quote! { #key });
		json(&key, &quote! { #value })
	});

	let (pattern, body) = match (field, fixed) {
		(Some(FieldAttributes { key: Some(_), .. }), Some(_)) => {
			return Err(Error::new_spanned(
				variant,
				"'body' replaces the field in the response, so 'key' does nothing. Remove one of them.",
			));
		}
		(Some(_), Some(fixed)) => (quote! { Self::#ident(value) }, Some(fixed)),
		(Some(FieldAttributes { key, from_ty: Some(_) }), None) => (
			quote! { Self::#ident(value) },
			Some(json(
				key.as_ref().unwrap_or(&error_key),
				&quote! { ::std::string::ToString::to_string(&value) },
			)),
		),
		(Some(FieldAttributes { key: Some(key), .. }), None) => {
			(quote! { Self::#ident(value) }, Some(json(key, &quote! { value })))
		}
		(Some(_), None) => (quote! { Self::#ident(value) }, Some(quote! { ::axum::Json(value) })),
		// Matches `A`, `A()` and `A {}`.
		(None, body) => (quote! { Self::#ident { .. } }, body),
	};

	// Without a use of it, rustc would call the field of a `#[body]` unused.
	let used = field.map(|_| quote! { let _ = &value; });
	let answer = body.map_or_else(|| status_code.clone(), |body| quote! { (#status_code, #body) });
	Ok(quote! {
		#pattern => {
			#used
			#log
			::axum::response::IntoResponse::into_response(#answer)
		}
	})
}

struct FieldAttributes {
	key: Option<TokenStream2>,
	from_ty: Option<Type>,
}

fn parse_field_attributes(fields: &syn::Fields) -> Result<Option<FieldAttributes>> {
	let mut fields = fields.iter();
	let Some(field) = fields.next() else {
		return Ok(None);
	};

	if field.ident.is_some() {
		return Err(syn::Error::new_spanned(
			field,
			"EnumIntoResponse only supports unnamed fields.",
		));
	}

	if let Some(field) = fields.next() {
		return Err(syn::Error::new_spanned(
			field,
			"EnumIntoResponse only supports up to one unnamed field.",
		));
	}

	let mut key = None;
	let mut from_ty = None;

	for attribute in &field.attrs {
		let Some(iden) = attribute.path().get_ident() else {
			return Err(Error::new_spanned(attribute, "You must name attributes"));
		};

		match iden.to_string().as_str() {
			"key" => {
				if let Meta::List(list) = &attribute.meta {
					let tokens = &list.tokens;
					key = Some(quote! {
						#tokens
					});
				} else {
					return Err(Error::new_spanned(attribute, "'key' attribute value must be a string"));
				}
			}

			"from" => {
				from_ty = Some(field.ty.clone());
			}

			_ => {}
		}
	}

	Ok(Some(FieldAttributes { key, from_ty }))
}

struct VariantAttributes {
	status_code: TokenStream2,
	body: Option<BodyAttribute>,
	is_logged: bool,
}

struct BodyAttribute {
	key: Option<String>,
	value: String,
}

impl Parse for BodyAttribute {
	fn parse(input: ParseStream) -> Result<Self> {
		let first = input.parse::<LitStr>()?;
		let mut second: Option<LitStr> = None;

		if input.peek(Token![=>]) {
			input.parse::<Token![=>]>()?;
			second = Some(input.parse::<LitStr>()?);
		}

		if let Some(value) = second {
			Ok(Self {
				key: Some(first.value()),
				value: value.value(),
			})
		} else {
			Ok(Self {
				key: None,
				value: first.value(),
			})
		}
	}
}

/// `NOT_FOUND` or `404`.
fn parse_status_code(input: ParseStream) -> Result<TokenStream2> {
	if !input.peek(LitInt) {
		let name = input.parse::<Ident>()?;
		return Ok(quote! { ::axum::http::StatusCode::#name });
	}

	let number = input.parse::<LitInt>()?;
	let code = number
		.base10_parse::<u16>()
		.ok()
		.filter(|code| (100..1000).contains(code))
		.ok_or_else(|| Error::new_spanned(&number, "A status code is a number from 100 to 999"))?;
	Ok(quote! { ::axum::http::StatusCode::from_u16(#code).expect("checked by EnumIntoResponse") })
}

fn parse_attributes(ident: &Ident, attributes: &Vec<Attribute>) -> Result<VariantAttributes> {
	if attributes.is_empty() {
		return Err(Error::new_spanned(
			ident,
			"You must specify the 'status_code' attribute",
		));
	}

	let mut status_code = None;
	let mut body = None;
	let mut is_logged = false;

	for attribute in attributes {
		let Some(iden) = attribute.path().get_ident() else {
			return Err(Error::new_spanned(ident, "You must name attributes"));
		};

		match iden.to_string().as_str() {
			"status_code" => {
				status_code = Some(attribute.parse_args_with(parse_status_code)?);
			}

			"body" => {
				body = Some(attribute.meta.require_list()?.parse_args::<BodyAttribute>()?);
			}

			"log" => {
				attribute.meta.require_path_only()?;
				is_logged = true;
			}

			_ => {}
		}
	}

	let Some(status_code) = status_code else {
		return Err(Error::new_spanned(ident, "'status_code' attribute must be specified"));
	};

	Ok(VariantAttributes {
		status_code,
		body,
		is_logged,
	})
}
