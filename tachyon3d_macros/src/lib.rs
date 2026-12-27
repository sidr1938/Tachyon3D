// Procedural Macros //
// Trying to avoid proc macros, or at most make it a very low-cost compilation overhead
// I'll add more convenience methods later on that might cause higher compilation times, but
// for now ill be focusing on ones that are lower overhead and needed
// I will be avoiding syn entirely though

use proc_macro::{TokenStream, TokenTree};

// Simple case
#[proc_macro_derive(Resource)]
pub fn derive_resource(input: TokenStream) -> TokenStream {
    mark(input, "::tachyon3d_internal::Resource")
}

#[proc_macro_derive(Component)]
pub fn derive_component(input: TokenStream) -> TokenStream {
    mark(input, "::tachyon3d_internal::ecs::Component")
}

// Write `impl TRAIT for NAME {}`. The gets-the-path-to-the-trait part is up to the caller
fn mark(input: TokenStream, path: &str) -> TokenStream {
    // Doc comments, attributes and `pub` come first, however many there are
    let mut tokens = input.into_iter().skip_while(|t| {
        !matches!(t, TokenTree::Ident(i) if matches!(i.to_string().as_str(), "struct" | "enum"))
    }).skip(1);
    let Some(TokenTree::Ident(name)) = tokens.next() else {
        return "compile_error!(\"only structs and enums can derive this\");".parse().unwrap();
    };
    if let Some(TokenTree::Punct(p)) = tokens.next() {
        if p.as_char() == '<' {
            return format!("compile_error!(\"`{name}` is generic: write `impl<T> {path} for {name}<T> {{}}` by hand\");").parse().unwrap();
        }
    }
    format!("impl {path} for {name} {{}}").parse().unwrap()
}
