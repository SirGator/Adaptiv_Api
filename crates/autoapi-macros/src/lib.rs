//! Generate a typed catalog inside an explicit Rust discovery boundary.
use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::quote;
use std::collections::{BTreeMap, BTreeSet};
use syn::{
    Attribute, Block, Expr, FnArg, ImplItem, Item, ItemImpl, ItemMod, LitInt, Member, Pat,
    ReceiverKind, ReturnType, Safety, Signature, Stmt, Token, Type, Visibility, parse_macro_input,
    parse_quote,
    visit::{self, Visit},
};

struct ModuleFile {
    vis: Visibility,
    name: syn::Ident,
    source: syn::LitStr,
}

impl syn::parse::Parse for ModuleFile {
    fn parse(input: syn::parse::ParseStream<'_>) -> syn::Result<Self> {
        let vis = input.parse()?;
        input.parse::<Token![mod]>()?;
        let name = input.parse()?;
        input.parse::<Token![,]>()?;
        let source = input.parse()?;
        Ok(Self { vis, name, source })
    }
}

/// Compile a standalone Rust module without adding any annotations to
/// its source. Use `autoapi::discover_file!(mod device, "src/device.rs");`
/// in place of the usual `mod device;` declaration.
#[proc_macro]
pub fn discover_file(input: TokenStream) -> TokenStream {
    let file = parse_macro_input!(input as ModuleFile);
    expand_file(file)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand_file(file: ModuleFile) -> syn::Result<Tokens> {
    use std::path::{Component, PathBuf};
    let ModuleFile { vis, name, source } = file;
    let error = |message| syn::Error::new(source.span(), message);
    let path = PathBuf::from(source.value());
    if path.extension().is_none_or(|ext| ext != "rs")
        || !path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(error("expected a relative .rs file inside the host crate"));
    }
    let root = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .and_then(|p| p.canonicalize().ok())
        .ok_or_else(|| error("cannot locate the host crate"))?;
    let full = root
        .join(path)
        .canonicalize()
        .map_err(|_| error("module file not found"))?;
    if !full.starts_with(root) || !full.is_file() {
        return Err(error("expected a regular file inside the host crate"));
    }
    let text =
        std::fs::read_to_string(full).map_err(|_| error("cannot read the module as UTF-8"))?;
    let syn::File { attrs, items, .. } = syn::parse_file(&text)
        .map_err(|e| syn::Error::new(source.span(), format!("invalid module source: {e}")))?;
    let expanded = module(parse_quote! { #vis mod #name { #(#attrs)* #(#items)* } })?;
    // Rustc tracks this file as an input even when only its contents
    // change. An ordinary filesystem read in a proc macro would miss this.
    Ok(quote! {
        const _: &str = ::core::include_str!(::core::concat!(::core::env!("CARGO_MANIFEST_DIR"), "/", #source));
        #expanded
    })
}

/// Discover public methods on an inherent impl, or direct public functions
/// and concrete public types in an inline module. Free functions are
/// observed passively and never probed.
#[proc_macro_attribute]
pub fn discover(args: TokenStream, input: TokenStream) -> TokenStream {
    if !args.is_empty() {
        return syn::Error::new(
            proc_macro2::Span::call_site(),
            "expected #[autoapi::discover]",
        )
        .into_compile_error()
        .into();
    }
    match parse_macro_input!(input as Item) {
        Item::Impl(item) => expand(item),
        Item::Mod(item) => module(item),
        other => Err(syn::Error::new_spanned(
            other,
            "expected an inherent impl or an inline module",
        )),
    }
    .unwrap_or_else(syn::Error::into_compile_error)
    .into()
}

// Keep the generated registry in the same build configuration as the
// declaration. Attributes such as inline or derive must stay on the original.
fn conditional(meta: &syn::Meta) -> Option<Tokens> {
    if meta.path().is_ident("cfg") {
        return Some(quote!(#meta));
    }
    let syn::Meta::List(list) = meta else {
        return None;
    };
    if !list.path.is_ident("cfg_attr") {
        return None;
    }
    let args = list
        .parse_args_with(syn::punctuated::Punctuated::<syn::Meta, Token![,]>::parse_terminated)
        .ok()?;
    let mut args = args.iter();
    let condition = args.next()?;
    let nested: Vec<_> = args.filter_map(conditional).collect();
    (!nested.is_empty()).then(|| quote!(cfg_attr(#condition, #(#nested),*)))
}

fn conditions(attrs: &[Attribute]) -> Vec<Tokens> {
    attrs
        .iter()
        .filter_map(|attr| conditional(&attr.meta))
        .map(|condition| quote!(#[#condition]))
        .collect()
}

fn entries(item: &mut ItemImpl) -> syn::Result<Vec<Tokens>> {
    let mut entries = Vec::new();
    for member in &mut item.items {
        if let ImplItem::Fn(m) = member {
            entries.push(entry(&mut m.attrs, &m.vis, &m.sig, &mut m.block, false)?);
        }
    }
    Ok(entries)
}

fn expand(mut item: ItemImpl) -> syn::Result<Tokens> {
    if item.trait_.is_some() {
        return Err(syn::Error::new_spanned(
            &item.self_ty,
            "choose an inherent impl",
        ));
    }
    let entries = entries(&mut item)?;
    let owner = &item.self_ty;
    let (generics, _, constraints) = item.generics.split_for_impl();
    let cfg = conditions(&item.attrs);
    Ok(quote! {
        #item
        #(#cfg)*
        impl #generics ::autoapi::Discover for #owner #constraints {
            fn registry() -> ::autoapi::Registry<Self> {
                let mut registry = ::autoapi::Registry::<Self>::default();
                #(#entries)*
                registry
            }
        }
    })
}

fn module(mut module: ItemMod) -> syn::Result<Tokens> {
    let Some((_, items)) = &mut module.content else {
        return Err(syn::Error::new_spanned(
            module.ident,
            "expected an inline module",
        ));
    };
    // Only types declared here are eligible. Multiple inherent impls can
    // contribute to the same registry without overlapping trait impls.
    let mut groups = BTreeMap::new();
    for item in items.iter() {
        let (ident, vis, generics, attrs) = match item {
            Item::Struct(t) => (&t.ident, &t.vis, &t.generics, &t.attrs),
            Item::Enum(t) => (&t.ident, &t.vis, &t.generics, &t.attrs),
            _ => continue,
        };
        if matches!(vis, Visibility::Public(_)) && generics.params.is_empty() {
            let cfg = conditions(attrs);
            groups.insert(ident.clone(), (cfg, Vec::new()));
        }
    }
    let mut functions = Vec::new();
    for item in items.iter_mut() {
        match item {
            Item::Fn(f) => functions.push(entry(&mut f.attrs, &f.vis, &f.sig, &mut f.block, true)?),
            Item::Impl(i) if i.trait_.is_none() && i.generics.params.is_empty() => {
                if let Type::Path(path) = &*i.self_ty
                    && let Some(id) = path.path.get_ident()
                    && let Some((_, parts)) = groups.get_mut(id)
                {
                    let entries = entries(i)?;
                    let cfg = conditions(&i.attrs);
                    parts.push(quote! {#(#cfg)* {#(#entries)*}});
                }
            }
            _ => {}
        }
    }
    for (owner, (cfg, parts)) in groups {
        if parts.is_empty() {
            continue;
        }
        items.push(parse_quote! {
            #(#cfg)*
            impl ::autoapi::Discover for #owner {
                fn registry() -> ::autoapi::Registry<Self> {
                    let mut registry=::autoapi::Registry::<Self>::default();
                    #(#parts)*
                    registry
                }
            }
        });
    }
    items.push(parse_quote! {
        /// Metadata of public free functions. No function is called.
        pub fn autoapi_functions() -> ::std::vec::Vec<::autoapi::Method> {
            let mut registry=::autoapi::Registry::<()>::default();
            #(#functions)*
            registry.inventory().copied().collect()
        }
    });
    Ok(quote!(#module))
}

#[derive(Default)]
struct Options {
    skip: bool,
    read_only: bool,
    versions: BTreeSet<u8>,
}

fn options(attrs: &mut Vec<Attribute>) -> syn::Result<Options> {
    let mut options = Options::default();
    for attr in std::mem::take(attrs) {
        if !attr.path().is_ident("autoapi") {
            attrs.push(attr);
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("skip") {
                options.skip = true;
            } else if meta.path.is_ident("read_only") {
                options.read_only = true;
            } else if meta.path.is_ident("versions") {
                let items;
                syn::parenthesized!(items in meta.input);
                let values = items.parse_terminated(|s| s.parse::<LitInt>(), Token![,])?;
                if values.is_empty() {
                    return Err(meta.error("expected a non-empty revision list"));
                }
                for value in values {
                    options.versions.insert(value.base10_parse()?);
                }
            } else {
                return Err(meta.error("expected skip, read_only or versions(...)"));
            }
            Ok(())
        })?;
    }
    Ok(options)
}

fn integer(ty: &Type) -> bool {
    let Type::Path(path) = ty else { return false };
    path.qself.is_none()
        && ["i8", "i16", "i32", "i64", "u8", "u16", "u32"]
            .iter()
            .any(|name| path.path.is_ident(name))
}

fn is_self(expr: &Expr) -> bool {
    matches!(expr,Expr::Path(p) if p.path.is_ident("self"))
}

fn field(expr: &syn::ExprField) -> Option<String> {
    if is_self(&expr.base)
        && let Member::Named(name) = &expr.member
    {
        return Some(name.to_string());
    }
    None
}

#[derive(Default)]
struct Dependencies {
    fields: BTreeSet<String>,
    calls: BTreeSet<String>,
}

impl<'ast> Visit<'ast> for Dependencies {
    fn visit_expr_field(&mut self, expr: &'ast syn::ExprField) {
        if let Some(name) = field(expr) {
            self.fields.insert(name);
        }
        visit::visit_expr_field(self, expr);
    }
    fn visit_expr_call(&mut self, expr: &'ast syn::ExprCall) {
        if let Expr::Path(path) = &*expr.func
            && let Some(name) = path.path.get_ident()
        {
            self.calls.insert(name.to_string());
        }
        visit::visit_expr_call(self, expr);
    }
    fn visit_expr_method_call(&mut self, expr: &'ast syn::ExprMethodCall) {
        if is_self(&expr.receiver) {
            self.calls.insert(expr.method.to_string());
        }
        visit::visit_expr_method_call(self, expr);
    }
}

fn datum(ty: &Type, value: Tokens) -> Option<Tokens> {
    if integer(ty) {
        return Some(quote!(::autoapi::Datum::Integer(i64::from(#value))));
    }
    match ty {
        Type::Path(t) if t.path.is_ident("bool") => Some(quote!(::autoapi::Datum::Bool(#value))),
        Type::Path(t) if t.path.is_ident("f32") || t.path.is_ident("f64") => {
            Some(quote!(::autoapi::Datum::Float(f64::from(#value))))
        }
        Type::Tuple(t) if t.elems.is_empty() => Some(quote!(::autoapi::Datum::Unit)),
        _ => None,
    }
}

// Instrument only scalar values. Never call Debug or Serialize on host objects.
fn instrument(sig: &Signature, body: &mut Block, output: &Type, free: bool) -> bool {
    let Some(convert) = datum(output, quote!(__result)) else {
        return false;
    };
    let mut inputs = Vec::new();
    for arg in &sig.inputs {
        let FnArg::Typed(arg) = arg else { continue };
        let Pat::Ident(pat) = &*arg.pat else {
            return false;
        };
        if !arg.attrs.is_empty() || pat.by_ref.is_some() || pat.subpat.is_some() {
            return false;
        }
        let ident = &pat.ident;
        let Some(value) = datum(&arg.ty, quote!(#ident)) else {
            return false;
        };
        inputs.push(value);
    }
    let owner = if free {
        quote!(module_path!())
    } else {
        quote!(::core::any::type_name::<Self>())
    };
    let name = &sig.ident;
    *body = parse_quote!({
        ::autoapi::__private::invoke(
            #owner,stringify!(#name),&[#(#inputs),*],
            || -> #output #body, |__result| #convert
        )
    });
    true
}

fn entry(
    attrs: &mut Vec<Attribute>,
    vis: &Visibility,
    sig: &Signature,
    body: &mut Block,
    free: bool,
) -> syn::Result<Tokens> {
    let opts = options(attrs)?;
    if opts.skip || !matches!(vis, Visibility::Public(_)) {
        return Ok(quote!());
    }
    let name = &sig.ident;
    let cfg = conditions(attrs);
    // Rust turns ordinary /// comments into literal doc attributes. Do not
    // evaluate macros or follow links while collecting a summary.
    let summary = attrs
        .iter()
        .find_map(|attr| {
            if attr.path().is_ident("doc")
                && let syn::Meta::NameValue(meta) = &attr.meta
                && let Expr::Lit(literal) = &meta.value
                && let syn::Lit::Str(text) = &literal.lit
            {
                return text
                    .value()
                    .lines()
                    .map(str::trim)
                    .find(|s| !s.is_empty())
                    .map(str::to_owned);
            }
            None
        })
        .unwrap_or_default();
    let params = sig.inputs.iter().filter_map(|arg| {
        let FnArg::Typed(arg) = arg else { return None };
        let (pat, ty) = (&arg.pat, &arg.ty);
        Some(quote!(::autoapi::Parameter {
            name: stringify!(#pat),
            ty: stringify!(#ty)
        }))
    });
    let output: Type = match &sig.output {
        ReturnType::Type(_, ty) => *ty.clone(),
        ReturnType::Default => parse_quote!(()),
    };
    let mut deps = Dependencies::default();
    deps.visit_block(body);
    let fields = deps.fields.iter();
    let calls = deps.calls.iter();
    let direct = match body.stmts.as_slice() {
        [Stmt::Expr(Expr::Field(expr), None)] => field(expr),
        _ => None,
    };
    let direct = match direct {
        Some(field) => quote!(Some(#field)),
        None => quote!(None),
    };

    let mut role = quote!(Metadata);
    let mut callback = quote!(::autoapi::__private::Callback::Metadata);
    let mut is_reader = false;
    let plain = matches!(sig.safety, Safety::Default)
        && sig.asyncness.is_none()
        && sig.constness.is_none()
        && sig.abi.is_none()
        && sig.variadic.is_none()
        && sig.generics.params.is_empty()
        && sig.generics.where_clause.is_none()
        && !attrs.iter().any(|a| a.path().is_ident("track_caller"));
    if plain
        && !free
        && let Some(receiver) = sig.receiver()
        && let ReceiverKind::Reference(_, None, mutable) = &receiver.kind
        && receiver.attrs.is_empty()
    {
        if mutable.is_none() && sig.inputs.len() == 1 && integer(&output) {
            is_reader = true;
            role = if opts.read_only {
                quote!(ReadOnly)
            } else {
                quote!(Reader)
            };
            callback = quote!(::autoapi::__private::Callback::Read(|state: &Self| i64::from(state.#name())));
        } else if mutable.is_some()
            && sig.inputs.len() == 2
            && matches!(&output, Type::Path(p) if p.path.is_ident("bool"))
            && let Some(FnArg::Typed(arg)) = sig.inputs.last()
            && arg.attrs.is_empty()
            && integer(&arg.ty)
            && let Pat::Ident(pat) = &*arg.pat
            && pat.by_ref.is_none()
            && pat.subpat.is_none()
        {
            let ty = &arg.ty;
            role = quote!(Writer);
            callback = quote!(::autoapi::__private::Callback::Write(|state: &mut Self, raw: i64| {
                let Ok(input) = <#ty as ::core::convert::TryFrom<i64>>::try_from(raw) else {return false};
                state.#name(input)
            }));
        }
    }
    if opts.read_only && !is_reader {
        return Err(syn::Error::new_spanned(
            sig,
            "read_only requires a supported public integer reader with &self and no other arguments",
        ));
    }
    let versions = opts.versions.iter();
    let traced = plain && instrument(sig, body, &output, free);
    Ok(quote! {
        #(#cfg)*
        registry.push(::autoapi::Method {
            name: stringify!(#name),
            signature: stringify!(#sig),
            summary: #summary,
            parameters: &[#(#params),*],
            output: stringify!(#output),
            role: ::autoapi::Role::#role,
            traced: #traced,
            fields: &[#(#fields),*],
            direct_field: #direct,
            calls: &[#(#calls),*],
            versions: &[#(#versions),*],
        },#callback);
    })
}
