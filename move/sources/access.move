module thorium::access {
    use std::vector;
    use sui::event;
    use sui::object::{Self, UID};
    use sui::transfer;
    use sui::tx_context::{Self, TxContext};
    use sui::vec_set::{Self, VecSet};

    // === Errors ===
    const ENotAllowlisted: u64 = 400;
    const EAlreadyAllowed: u64 = 401;
    const ENotAllowed: u64 = 402;
    const ECannotRemoveAdmin: u64 = 403;

    /// Capability held by the contract owner to manage the testnet allowlist.
    public struct AccessAdminCap has key, store {
        id: UID,
    }

    /// Shared on-chain allowlist controlling which wallet addresses may access Thorium.
    public struct AccessRegistry has key {
        id: UID,
        admin: address,
        allowed_addresses: VecSet<address>,
    }

    // === Events ===
    public struct AddressAccessUpdated has copy, drop {
        account: address,
        allowed: bool,
    }

    fun init(ctx: &mut TxContext) {
        let sender = tx_context::sender(ctx);
        let mut allowed = vec_set::empty<address>();
        vec_set::insert(&mut allowed, sender);

        let registry = AccessRegistry {
            id: object::new(ctx),
            admin: sender,
            allowed_addresses: allowed,
        };
        let cap = AccessAdminCap {
            id: object::new(ctx),
        };
        transfer::share_object(registry);
        transfer::transfer(cap, sender);
    }

    /// Admin-only: adds a wallet address to the allowlist.
    public entry fun add_address(
        registry: &mut AccessRegistry,
        _cap: &AccessAdminCap,
        account: address,
    ) {
        assert!(!vec_set::contains(&registry.allowed_addresses, &account), EAlreadyAllowed);
        vec_set::insert(&mut registry.allowed_addresses, account);
        event::emit(AddressAccessUpdated { account, allowed: true });
    }

    /// Admin-only: adds multiple wallet addresses to the allowlist in one transaction.
    public entry fun add_addresses(
        registry: &mut AccessRegistry,
        _cap: &AccessAdminCap,
        accounts: vector<address>,
    ) {
        let len = vector::length(&accounts);
        let mut i = 0;
        while (i < len) {
            let account = *vector::borrow(&accounts, i);
            if (!vec_set::contains(&registry.allowed_addresses, &account)) {
                vec_set::insert(&mut registry.allowed_addresses, account);
                event::emit(AddressAccessUpdated { account, allowed: true });
            };
            i = i + 1;
        };
    }

    /// Admin-only: removes a wallet address from the allowlist.
    public entry fun remove_address(
        registry: &mut AccessRegistry,
        _cap: &AccessAdminCap,
        account: address,
    ) {
        assert!(account != registry.admin, ECannotRemoveAdmin);
        assert!(vec_set::contains(&registry.allowed_addresses, &account), ENotAllowed);
        vec_set::remove(&mut registry.allowed_addresses, &account);
        event::emit(AddressAccessUpdated { account, allowed: false });
    }

    // === Read & Gate Helpers ===

    public fun is_allowed(registry: &AccessRegistry, account: address): bool {
        account == registry.admin || vec_set::contains(&registry.allowed_addresses, &account)
    }

    public fun assert_allowed(registry: &AccessRegistry, account: address) {
        assert!(is_allowed(registry, account), ENotAllowlisted);
    }

    public fun allowed_count(registry: &AccessRegistry): u64 {
        vec_set::length(&registry.allowed_addresses)
    }

    #[test_only]
    public fun init_for_testing(ctx: &mut TxContext) {
        init(ctx);
    }
}
