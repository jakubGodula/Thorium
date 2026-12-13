module thorium::registry {
    use std::string::String;
    use sui::event;
    use sui::object::{Self, UID};
    use sui::table::{Self, Table};
    use sui::transfer;
    use sui::tx_context::{Self, TxContext};
    use thorium::access::{Self, AccessRegistry};

    // === Errors ===
    const EBehaviorAlreadyExists: u64 = 200;

    /// Verified malicious binary entry backed by an on-chain zk proof.
    public struct MaliciousBinaryEntry has copy, drop, store {
        binary_sha256: vector<u8>,
        behavior_pattern_id: u32,
        evidence_commitment: vector<u8>,
        nullifier: vector<u8>,
        verified_at_epoch: u64,
        reporter: address,
    }

    /// Publicly readable malicious behavior pattern definition.
    public struct BehaviorPattern has copy, drop, store {
        pattern_id: u32,
        name: String,
        description: String,
        severity: u8,
        creator: address,
    }

    /// Crowdsourced blocking / security rule for eBPF enforcement.
    public struct BlockingRule has copy, drop, store {
        rule_id: u64,
        pattern_id: u32,
        name: String,
        target_hash: vector<u8>,
        author: address,
        active: bool,
    }

    /// Shared global registries for malicious binaries, behaviors, and blocking rules.
    public struct GlobalRegistry has key {
        id: UID,
        malicious_binaries: Table<vector<u8>, MaliciousBinaryEntry>,
        used_nullifiers: Table<vector<u8>, bool>,
        behaviors: Table<u32, BehaviorPattern>,
        rules: Table<u64, BlockingRule>,
        next_rule_id: u64,
        verified_binary_count: u64,
    }

    // === Events ===
    public struct BehaviorRegistered has copy, drop {
        pattern_id: u32,
        name: String,
        severity: u8,
    }

    public struct BlockingRulePublished has copy, drop {
        rule_id: u64,
        pattern_id: u32,
        author: address,
    }

    fun init(ctx: &mut TxContext) {
        let registry = GlobalRegistry {
            id: object::new(ctx),
            malicious_binaries: table::new(ctx),
            used_nullifiers: table::new(ctx),
            behaviors: table::new(ctx),
            rules: table::new(ctx),
            next_rule_id: 1,
            verified_binary_count: 0,
        };
        transfer::share_object(registry);
    }

    /// Register a new behavior pattern in the public Behavior Registry.
    public entry fun register_behavior(
        access: &AccessRegistry,
        registry: &mut GlobalRegistry,
        pattern_id: u32,
        name: String,
        description: String,
        severity: u8,
        ctx: &TxContext,
    ) {
        let sender = tx_context::sender(ctx);
        access::assert_allowed(access, sender);
        assert!(!table::contains(&registry.behaviors, pattern_id), EBehaviorAlreadyExists);
        let pattern = BehaviorPattern {
            pattern_id,
            name,
            description,
            severity,
            creator: sender,
        };
        event::emit(BehaviorRegistered {
            pattern_id,
            name: pattern.name,
            severity,
        });
        table::add(&mut registry.behaviors, pattern_id, pattern);
    }

    /// Publish a crowdsourced blocking rule to the public Blocking/Security Rules Registry.
    public entry fun publish_blocking_rule(
        access: &AccessRegistry,
        registry: &mut GlobalRegistry,
        pattern_id: u32,
        name: String,
        target_hash: vector<u8>,
        ctx: &TxContext,
    ) {
        let author = tx_context::sender(ctx);
        access::assert_allowed(access, author);
        let rule_id = registry.next_rule_id;
        registry.next_rule_id = rule_id + 1;

        let rule = BlockingRule {
            rule_id,
            pattern_id,
            name,
            target_hash,
            author,
            active: true,
        };
        event::emit(BlockingRulePublished {
            rule_id,
            pattern_id,
            author,
        });
        table::add(&mut registry.rules, rule_id, rule);
    }

    /// Package-internal writer: only `thorium::verifier` can insert zk-verified binaries.
    public(package) fun insert_verified_binary(
        registry: &mut GlobalRegistry,
        binary_sha256: vector<u8>,
        behavior_pattern_id: u32,
        evidence_commitment: vector<u8>,
        nullifier: vector<u8>,
        ctx: &TxContext,
    ) {
        let entry = MaliciousBinaryEntry {
            binary_sha256,
            behavior_pattern_id,
            evidence_commitment,
            nullifier,
            verified_at_epoch: tx_context::epoch(ctx),
            reporter: tx_context::sender(ctx),
        };
        table::add(&mut registry.malicious_binaries, entry.binary_sha256, entry);
        table::add(&mut registry.used_nullifiers, entry.nullifier, true);
        registry.verified_binary_count = registry.verified_binary_count + 1;
    }

    // === Public Read Helpers ===

    public fun has_malicious_binary(registry: &GlobalRegistry, binary_sha256: &vector<u8>): bool {
        table::contains(&registry.malicious_binaries, *binary_sha256)
    }

    public fun has_nullifier(registry: &GlobalRegistry, nullifier: &vector<u8>): bool {
        table::contains(&registry.used_nullifiers, *nullifier)
    }

    public fun verified_binary_count(registry: &GlobalRegistry): u64 {
        registry.verified_binary_count
    }

    public fun rule_count(registry: &GlobalRegistry): u64 {
        table::length(&registry.rules)
    }

    #[test_only]
    public fun init_for_testing(ctx: &mut TxContext) {
        init(ctx);
    }
}

