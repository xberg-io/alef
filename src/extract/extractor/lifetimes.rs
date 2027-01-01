//! Which explicit lifetimes a signature can lose without changing its meaning.

use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;

/// Whether a trait method still means the same once its lifetimes are elided, which is how a
/// generated `impl` declares it: an output lifetime has to be the one elision would pick, and no
/// lifetime may bound another. ~keep
pub(super) fn elision_equivalent(signature: &syn::Signature) -> bool {
    let declared: Vec<&syn::LifetimeParam> = signature.generics.lifetimes().collect();
    let bounded = declared.iter().any(|param| !param.bounds.is_empty());
    if bounded || (!declared.is_empty() && signature.generics.where_clause.is_some()) {
        return false;
    }
    let receiver = signature.receiver();
    let inputs: Vec<String> = signature
        .inputs
        .iter()
        .filter(|input| !matches!(input, syn::FnArg::Receiver(_)))
        .flat_map(|input| lifetimes_in(input.to_token_stream()))
        .collect();
    let mut output = lifetimes_in(signature.output.to_token_stream());
    output.retain(|name| declared.iter().any(|param| param.lifetime.ident == name));
    output.iter().all(|name| match receiver {
        // Elision gives the output the receiver's lifetime, which no argument may share. ~keep
        Some(receiver) => {
            let own = receiver_lifetime(receiver).is_some_and(|lifetime| lifetime.ident == name);
            own && !inputs.contains(name)
        }
        // Without a receiver, only a lone argument has a lifetime to hand on. ~keep
        None => signature.inputs.len() == 1 && inputs.len() == 1 && inputs[0] == *name,
    })
}

fn receiver_lifetime(receiver: &syn::Receiver) -> Option<&syn::Lifetime> {
    match &receiver.kind {
        syn::ReceiverKind::Reference(_, lifetime, _) => lifetime.as_ref(),
        syn::ReceiverKind::Typed(_, ty) => match ty.as_ref() {
            syn::Type::Reference(reference) => reference.lifetime.as_ref(),
            _ => None,
        },
        _ => None,
    }
}

/// The name of every lifetime written in `tokens`, once for each place.
fn lifetimes_in(tokens: TokenStream) -> Vec<String> {
    let mut names = Vec::new();
    let mut quoted = false;
    for token in tokens {
        match token {
            TokenTree::Punct(punct) => quoted = punct.as_char() == '\'',
            TokenTree::Ident(ident) => {
                if std::mem::take(&mut quoted) {
                    names.push(ident.to_string());
                }
            }
            TokenTree::Group(group) => names.extend(lifetimes_in(group.stream())),
            TokenTree::Literal(_) => {}
        }
    }
    names
}
