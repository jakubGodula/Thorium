module thorium::config {
    use sui::object::{Self, UID};
    use sui::tx_context::{Self, TxContext};
    use sui::transfer;
    use std::string::{String};
    use std::vector;

    /// The main configuration object for the XDR
    public struct XDRConfig has key {
        id: UID,
        version: u64,
        admin: address,
        authorized_nodes: vector<address>,
        immutable_rules_hash: String,
        threat_threshold: u8
    }

    /// Error codes
    const ENotAuthorized: u64 = 0;

    /// Initialize the XDR config
    fun init(ctx: &mut TxContext) {
        let config = XDRConfig {
            id: object::new(ctx),
            version: 1,
            admin: tx_context::sender(ctx),
            authorized_nodes: vector::empty<address>(),
            immutable_rules_hash: std::string::utf8(b"QmDefaultRulesHash"),
            threat_threshold: 75
        };
        transfer::share_object(config);
    }

    /// Add a new authorized agent node
    public entry fun add_node(config: &mut XDRConfig, node: address, ctx: &mut TxContext) {
        assert!(tx_context::sender(ctx) == config.admin, ENotAuthorized);
        vector::push_back(&mut config.authorized_nodes, node);
    }

    /// Update the detection rules (Config storage on-chain)
    public entry fun update_rules(config: &mut XDRConfig, new_hash: String, ctx: &mut TxContext) {
        assert!(tx_context::sender(ctx) == config.admin, ENotAuthorized);
        config.immutable_rules_hash = new_hash;
        config.version = config.version + 1;
    }

    /// Change threat threshold
    public entry fun set_threshold(config: &mut XDRConfig, threshold: u8, ctx: &mut TxContext) {
        assert!(tx_context::sender(ctx) == config.admin, ENotAuthorized);
        config.threat_threshold = threshold;
    }
}
