// Every HTTPS connection the app opens (updates, GIFs, previews, downloads)
// offers the hybrid post-quantum key exchange X25519MLKEM768 first, and falls
// back to classical X25519 with servers that do not speak it. This protects
// the transport only: WhatsApp messages keep the protocol WhatsApp defines.

// Libraries build their TLS clients from the process default, so this has to
// run before the first one does.
pub fn install() {
    // Fails only if a provider is already in place, which keeps it.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_post_quantum_hybrid_is_offered_first() {
        super::install();
        let provider = rustls::crypto::CryptoProvider::get_default().unwrap();
        assert_eq!(
            provider.kx_groups[0].name(),
            rustls::NamedGroup::X25519MLKEM768
        );
        assert!(
            provider
                .kx_groups
                .iter()
                .any(|group| group.name() == rustls::NamedGroup::X25519)
        );
    }
}
