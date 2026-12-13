module thorium::org {
    use std::hash;
    use std::string::{Self, String};
    use std::vector;
    use sui::event;
    use sui::object::{Self, ID, UID};
    use sui::table::{Self, Table};
    use sui::transfer;
    use sui::tx_context::{Self, TxContext};
    use sui::vec_set::{Self, VecSet};
    use thorium::access::{Self, AccessRegistry};

    // === Errors ===
    const ENotAuthorized: u64 = 100;
    const EListNotFound: u64 = 101;
    const EGroupNotFound: u64 = 102;
    const EListIsPrivate: u64 = 103;
    const EAlreadyMember: u64 = 104;
    const ENotMember: u64 = 105;
    const EInvalidInvite: u64 = 106;
    const EInviteExpired: u64 = 107;
    const EInviteAlreadyExists: u64 = 108;
    const EInvalidInviteHashLen: u64 = 109;
    const EInvalidBatchSize: u64 = 110;
    const ENotOwner: u64 = 111;
    const EInvalidPolicy: u64 = 112;

    const MAX_BULK_INVITES: u64 = 500;

    // === Permission Bitmask ===
    const PERM_VIEW_TELEMETRY: u32 = 1;     // 0x01
    const PERM_ADD_NOTES: u32 = 2;          // 0x02
    const PERM_TRIAGE_CASES: u32 = 4;       // 0x04
    const PERM_LIVE_RESPONSE: u32 = 8;      // 0x08
    const PERM_MANAGE_DETECTION: u32 = 16;  // 0x10
    const PERM_MANAGE_FLEET: u32 = 32;      // 0x20
    const PERM_MANAGE_USERS: u32 = 64;      // 0x40
    const PERM_MANAGE_ADMINS: u32 = 128;    // 0x80

    /// Root capability minted to the creator of an `Organization`.
    public struct OrgAdminCap has key, store {
        id: UID,
        org_id: ID,
    }

    /// Named RBAC & data-visibility policy group within an `Organization`.
    public struct GroupPolicy has copy, drop, store {
        group_id: u64,
        name: String,
        anonymized_only: bool,
        permissions_bitmask: u32,
        is_system: bool,
    }

    /// Binds a Sui wallet account to a `GroupPolicy` inside an `Organization`.
    public struct MemberRecord has copy, drop, store {
        account: address,
        group_id: u64,
        added_by: address,
        joined_epoch: u64,
    }

    /// Single-use user / community investigator invite commitment.
    public struct MemberInvite has copy, drop, store {
        group_id: u64,
        expires_epoch: u64,
    }

    /// A public or private list of blocked binary hashes & rule IDs curated by an org.
    public struct RuleList has store {
        list_id: u64,
        name: String,
        is_public: bool,
        binary_hashes: VecSet<vector<u8>>,
        rule_ids: VecSet<u64>,
    }

    /// Reference to an approved list (own org or another org's public list).
    public struct ListSubscription has copy, drop, store {
        org_id: ID,
        list_id: u64,
    }

    /// Organization shared object managing multi-admin IAM, group policy engine,
    /// community investigator invites, invite-only device fleet, and rule lists.
    public struct Organization has key {
        id: UID,
        name: String,
        owner: address,
        admins: VecSet<address>,
        groups: vector<GroupPolicy>,
        next_group_id: u64,
        members: vector<MemberRecord>,
        member_invites: Table<vector<u8>, MemberInvite>,
        member_invite_count: u64,
        devices: VecSet<address>,
        provers: VecSet<address>,
        /// Maps 32-byte `sha2_256(invite_preimage)` -> `expires_epoch` (`0` = no expiry).
        pending_invites: Table<vector<u8>, u64>,
        invite_count: u64,
        use_shared_prover_pool: bool,
        next_list_id: u64,
        lists: Table<u64, RuleList>,
        subscriptions: VecSet<ListSubscription>,
    }

    /// Global shared pool of community/operator prover nodes that orgs can opt into.
    public struct SharedProverPool has key {
        id: UID,
        provers: VecSet<address>,
    }

    // === Events ===
    public struct OrgCreated has copy, drop {
        org_id: ID,
        owner: address,
        name: String,
    }

    public struct AdminUpdated has copy, drop {
        org_id: ID,
        admin: address,
        added: bool,
    }

    public struct GroupPolicySaved has copy, drop {
        org_id: ID,
        group_id: u64,
        name: String,
        anonymized_only: bool,
        permissions_bitmask: u32,
    }

    public struct MemberUpdated has copy, drop {
        org_id: ID,
        account: address,
        group_id: u64,
        removed: bool,
    }

    public struct InviteCreated has copy, drop {
        org_id: ID,
        invite_hash: vector<u8>,
        expires_epoch: u64,
    }

    public struct InviteBatchCreated has copy, drop {
        org_id: ID,
        count: u64,
        expires_epoch: u64,
    }

    public struct InviteRedeemed has copy, drop {
        org_id: ID,
        invite_hash: vector<u8>,
        device: address,
    }

    public struct InviteRevoked has copy, drop {
        org_id: ID,
        invite_hash: vector<u8>,
    }

    public struct DeviceUpdated has copy, drop {
        org_id: ID,
        device: address,
        added: bool,
    }

    public struct ProverUpdated has copy, drop {
        org_id: ID,
        prover: address,
        added: bool,
    }

    public struct ListCreated has copy, drop {
        org_id: ID,
        list_id: u64,
        name: String,
        is_public: bool,
    }

    fun init(ctx: &mut TxContext) {
        let pool = SharedProverPool {
            id: object::new(ctx),
            provers: vec_set::empty(),
        };
        transfer::share_object(pool);
    }

    fun default_groups(): vector<GroupPolicy> {
        let mut g = vector::empty<GroupPolicy>();
        vector::push_back(&mut g, GroupPolicy {
            group_id: 1,
            name: string::utf8(b"Org Admins"),
            anonymized_only: false,
            permissions_bitmask: 0x7F,
            is_system: true,
        });
        vector::push_back(&mut g, GroupPolicy {
            group_id: 2,
            name: string::utf8(b"SOC Responders"),
            anonymized_only: false,
            permissions_bitmask: 0x1F,
            is_system: true,
        });
        vector::push_back(&mut g, GroupPolicy {
            group_id: 3,
            name: string::utf8(b"Internal Analysts"),
            anonymized_only: false,
            permissions_bitmask: 0x07,
            is_system: true,
        });
        vector::push_back(&mut g, GroupPolicy {
            group_id: 4,
            name: string::utf8(b"Community Investigators"),
            anonymized_only: true,
            permissions_bitmask: 0x03,
            is_system: true,
        });
        g
    }

    /// Creates an `Organization` seeded with the 4 standard Group Policies and transfers `OrgAdminCap` to sender.
    public entry fun create_org(access: &AccessRegistry, name: String, ctx: &mut TxContext) {
        let sender = tx_context::sender(ctx);
        access::assert_allowed(access, sender);
        let org_uid = object::new(ctx);
        let org_id = object::uid_to_inner(&org_uid);

        let org = Organization {
            id: org_uid,
            name,
            owner: sender,
            admins: vec_set::empty(),
            groups: default_groups(),
            next_group_id: 5,
            members: vector::empty(),
            member_invites: table::new(ctx),
            member_invite_count: 0,
            devices: vec_set::empty(),
            provers: vec_set::empty(),
            pending_invites: table::new(ctx),
            invite_count: 0,
            use_shared_prover_pool: true,
            next_list_id: 1,
            lists: table::new(ctx),
            subscriptions: vec_set::empty(),
        };

        let cap = OrgAdminCap {
            id: object::new(ctx),
            org_id,
        };

        event::emit(OrgCreated {
            org_id,
            owner: sender,
            name: org.name,
        });

        transfer::share_object(org);
        transfer::transfer(cap, sender);
    }

    // === Internal Policy Resolution ===

    fun find_group_idx(groups: &vector<GroupPolicy>, group_id: u64): (bool, u64) {
        let len = vector::length(groups);
        let mut i = 0;
        while (i < len) {
            if (vector::borrow(groups, i).group_id == group_id) {
                return (true, i)
            };
            i = i + 1;
        };
        (false, 0)
    }

    fun find_member_idx(members: &vector<MemberRecord>, account: address): (bool, u64) {
        let len = vector::length(members);
        let mut i = 0;
        while (i < len) {
            if (vector::borrow(members, i).account == account) {
                return (true, i)
            };
            i = i + 1;
        };
        (false, 0)
    }

    public fun effective_permissions(org: &Organization, account: address): (u32, bool) {
        if (account == org.owner) {
            return (0xFF, false)
        };
        if (vec_set::contains(&org.admins, &account)) {
            return (0x7F, false)
        };
        let (found_m, m_idx) = find_member_idx(&org.members, account);
        if (!found_m) {
            return (0, true)
        };
        let gid = vector::borrow(&org.members, m_idx).group_id;
        let (found_g, g_idx) = find_group_idx(&org.groups, gid);
        if (!found_g) {
            return (0, true)
        };
        let gp = vector::borrow(&org.groups, g_idx);
        (gp.permissions_bitmask, gp.anonymized_only)
    }

    public fun has_permission(org: &Organization, account: address, perm: u32): bool {
        let (mask, _) = effective_permissions(org, account);
        (mask & perm) == perm
    }

    // === Admin, Group Policy & User / Investigator Management ===

    /// Owner-only: delegates `Org Admins` privileges to `admin`.
    public entry fun add_admin(org: &mut Organization, admin: address, ctx: &TxContext) {
        assert!(tx_context::sender(ctx) == org.owner, ENotOwner);
        assert!(!vec_set::contains(&org.admins, &admin), EAlreadyMember);
        vec_set::insert(&mut org.admins, admin);
        event::emit(AdminUpdated {
            org_id: object::id(org),
            admin,
            added: true,
        });
    }

    /// Owner-only: revokes delegated admin privileges.
    public entry fun revoke_admin(org: &mut Organization, admin: address, ctx: &TxContext) {
        assert!(tx_context::sender(ctx) == org.owner, ENotOwner);
        assert!(vec_set::contains(&org.admins, &admin), ENotMember);
        vec_set::remove(&mut org.admins, &admin);
        event::emit(AdminUpdated {
            org_id: object::id(org),
            admin,
            added: false,
        });
    }

    /// Creates (`group_id == 0`) or updates an existing `GroupPolicy`.
    /// Enforces safety invariant: `anonymized_only` groups cannot hold live-response, fleet, or IAM permissions.
    public entry fun upsert_group_policy(
        org: &mut Organization,
        group_id: u64,
        name: String,
        anonymized_only: bool,
        permissions_bitmask: u32,
        ctx: &TxContext,
    ) {
        assert!(has_permission(org, tx_context::sender(ctx), PERM_MANAGE_USERS), ENotAuthorized);
        if (anonymized_only) {
            let forbidden = PERM_LIVE_RESPONSE | PERM_MANAGE_DETECTION | PERM_MANAGE_FLEET | PERM_MANAGE_USERS | PERM_MANAGE_ADMINS;
            assert!((permissions_bitmask & forbidden) == 0, EInvalidPolicy);
        };

        let resolved_id = if (group_id == 0) {
            let nid = org.next_group_id;
            org.next_group_id = nid + 1;
            vector::push_back(&mut org.groups, GroupPolicy {
                group_id: nid,
                name,
                anonymized_only,
                permissions_bitmask,
                is_system: false,
            });
            nid
        } else {
            let (found, idx) = find_group_idx(&org.groups, group_id);
            assert!(found, EGroupNotFound);
            let gp = vector::borrow_mut(&mut org.groups, idx);
            gp.name = name;
            gp.anonymized_only = anonymized_only;
            gp.permissions_bitmask = permissions_bitmask;
            group_id
        };

        event::emit(GroupPolicySaved {
            org_id: object::id(org),
            group_id: resolved_id,
            name,
            anonymized_only,
            permissions_bitmask,
        });
    }

    /// Directly assigns or updates an account's `GroupPolicy` membership (e.g., SOC Analyst or Community Investigator).
    public entry fun assign_member_group(
        org: &mut Organization,
        account: address,
        group_id: u64,
        ctx: &TxContext,
    ) {
        let sender = tx_context::sender(ctx);
        assert!(has_permission(org, sender, PERM_MANAGE_USERS), ENotAuthorized);
        let (found_g, _) = find_group_idx(&org.groups, group_id);
        assert!(found_g, EGroupNotFound);

        let (found_m, m_idx) = find_member_idx(&org.members, account);
        if (found_m) {
            vector::borrow_mut(&mut org.members, m_idx).group_id = group_id;
        } else {
            vector::push_back(&mut org.members, MemberRecord {
                account,
                group_id,
                added_by: sender,
                joined_epoch: tx_context::epoch(ctx),
            });
        };

        event::emit(MemberUpdated {
            org_id: object::id(org),
            account,
            group_id,
            removed: false,
        });
    }

    public entry fun remove_member(org: &mut Organization, account: address, ctx: &TxContext) {
        assert!(has_permission(org, tx_context::sender(ctx), PERM_MANAGE_USERS), ENotAuthorized);
        let (found_m, m_idx) = find_member_idx(&org.members, account);
        assert!(found_m, ENotMember);
        let rec = vector::remove(&mut org.members, m_idx);
        event::emit(MemberUpdated {
            org_id: object::id(org),
            account,
            group_id: rec.group_id,
            removed: true,
        });
    }

    /// Issues a single-use SHA-256 user/investigator invite commitment bound to `group_id`.
    public entry fun create_member_invite(
        org: &mut Organization,
        group_id: u64,
        invite_hash: vector<u8>,
        expires_epoch: u64,
        ctx: &TxContext,
    ) {
        assert!(has_permission(org, tx_context::sender(ctx), PERM_MANAGE_USERS), ENotAuthorized);
        let (found_g, _) = find_group_idx(&org.groups, group_id);
        assert!(found_g, EGroupNotFound);
        assert!(vector::length(&invite_hash) == 32, EInvalidInviteHashLen);
        assert!(!table::contains(&org.member_invites, invite_hash), EInviteAlreadyExists);

        table::add(&mut org.member_invites, invite_hash, MemberInvite {
            group_id,
            expires_epoch,
        });
        org.member_invite_count = org.member_invite_count + 1;
    }

    /// Redeems a single-use user/investigator invite code (`thor_usr_...`), adding caller to `group_id`.
    public entry fun accept_member_invite(
        org: &mut Organization,
        invite_preimage: vector<u8>,
        ctx: &TxContext,
    ) {
        let invite_hash = hash::sha2_256(invite_preimage);
        assert!(table::contains(&org.member_invites, invite_hash), EInvalidInvite);

        let inv = table::remove(&mut org.member_invites, invite_hash);
        org.member_invite_count = org.member_invite_count - 1;

        if (inv.expires_epoch > 0) {
            assert!(tx_context::epoch(ctx) <= inv.expires_epoch, EInviteExpired);
        };

        let sender = tx_context::sender(ctx);
        let (found_m, m_idx) = find_member_idx(&org.members, sender);
        if (found_m) {
            vector::borrow_mut(&mut org.members, m_idx).group_id = inv.group_id;
        } else {
            vector::push_back(&mut org.members, MemberRecord {
                account: sender,
                group_id: inv.group_id,
                added_by: org.owner,
                joined_epoch: tx_context::epoch(ctx),
            });
        };

        event::emit(MemberUpdated {
            org_id: object::id(org),
            account: sender,
            group_id: inv.group_id,
            removed: false,
        });
    }

    // === Invite-Only Endpoint Enrollment ===

    public entry fun create_invite(
        org: &mut Organization,
        invite_hash: vector<u8>,
        expires_epoch: u64,
        ctx: &TxContext,
    ) {
        assert!(has_permission(org, tx_context::sender(ctx), PERM_MANAGE_FLEET), ENotAuthorized);
        assert!(vector::length(&invite_hash) == 32, EInvalidInviteHashLen);
        assert!(!table::contains(&org.pending_invites, invite_hash), EInviteAlreadyExists);

        table::add(&mut org.pending_invites, invite_hash, expires_epoch);
        org.invite_count = org.invite_count + 1;

        event::emit(InviteCreated {
            org_id: object::id(org),
            invite_hash,
            expires_epoch,
        });
    }

    public entry fun create_invites_bulk(
        org: &mut Organization,
        invite_hashes: vector<vector<u8>>,
        expires_epoch: u64,
        ctx: &TxContext,
    ) {
        assert!(has_permission(org, tx_context::sender(ctx), PERM_MANAGE_FLEET), ENotAuthorized);
        let len = vector::length(&invite_hashes);
        assert!(len > 0 && len <= MAX_BULK_INVITES, EInvalidBatchSize);

        let mut i = 0;
        while (i < len) {
            let invite_hash = *vector::borrow(&invite_hashes, i);
            assert!(vector::length(&invite_hash) == 32, EInvalidInviteHashLen);
            assert!(!table::contains(&org.pending_invites, invite_hash), EInviteAlreadyExists);
            table::add(&mut org.pending_invites, invite_hash, expires_epoch);
            i = i + 1;
        };

        org.invite_count = org.invite_count + len;

        event::emit(InviteBatchCreated {
            org_id: object::id(org),
            count: len,
            expires_epoch,
        });
    }

    public entry fun revoke_invite(
        org: &mut Organization,
        invite_hash: vector<u8>,
        ctx: &TxContext,
    ) {
        assert!(has_permission(org, tx_context::sender(ctx), PERM_MANAGE_FLEET), ENotAuthorized);
        assert!(table::contains(&org.pending_invites, invite_hash), EInvalidInvite);

        let _ = table::remove(&mut org.pending_invites, invite_hash);
        org.invite_count = org.invite_count - 1;

        event::emit(InviteRevoked {
            org_id: object::id(org),
            invite_hash,
        });
    }

    public entry fun enroll_with_invite(
        org: &mut Organization,
        invite_preimage: vector<u8>,
        device: address,
        ctx: &TxContext,
    ) {
        let invite_hash = hash::sha2_256(invite_preimage);
        assert!(table::contains(&org.pending_invites, invite_hash), EInvalidInvite);

        let expires_epoch = table::remove(&mut org.pending_invites, invite_hash);
        org.invite_count = org.invite_count - 1;

        if (expires_epoch > 0) {
            assert!(tx_context::epoch(ctx) <= expires_epoch, EInviteExpired);
        };

        assert!(!vec_set::contains(&org.devices, &device), EAlreadyMember);
        vec_set::insert(&mut org.devices, device);

        event::emit(InviteRedeemed {
            org_id: object::id(org),
            invite_hash,
            device,
        });
        event::emit(DeviceUpdated {
            org_id: object::id(org),
            device,
            added: true,
        });
    }

    public entry fun revoke_device(
        org: &mut Organization,
        device: address,
        ctx: &TxContext,
    ) {
        assert!(has_permission(org, tx_context::sender(ctx), PERM_MANAGE_FLEET), ENotAuthorized);
        assert!(vec_set::contains(&org.devices, &device), ENotMember);
        vec_set::remove(&mut org.devices, &device);
        event::emit(DeviceUpdated {
            org_id: object::id(org),
            device,
            added: false,
        });
    }

    public entry fun assign_prover(
        org: &mut Organization,
        prover: address,
        ctx: &TxContext,
    ) {
        assert!(has_permission(org, tx_context::sender(ctx), PERM_MANAGE_FLEET), ENotAuthorized);
        assert!(!vec_set::contains(&org.provers, &prover), EAlreadyMember);
        vec_set::insert(&mut org.provers, prover);
        event::emit(ProverUpdated {
            org_id: object::id(org),
            prover,
            added: true,
        });
    }

    public entry fun remove_prover(
        org: &mut Organization,
        prover: address,
        ctx: &TxContext,
    ) {
        assert!(has_permission(org, tx_context::sender(ctx), PERM_MANAGE_FLEET), ENotAuthorized);
        assert!(vec_set::contains(&org.provers, &prover), ENotMember);
        vec_set::remove(&mut org.provers, &prover);
        event::emit(ProverUpdated {
            org_id: object::id(org),
            prover,
            added: false,
        });
    }

    public entry fun set_shared_prover_pool(
        org: &mut Organization,
        enabled: bool,
        ctx: &TxContext,
    ) {
        assert!(has_permission(org, tx_context::sender(ctx), PERM_MANAGE_FLEET), ENotAuthorized);
        org.use_shared_prover_pool = enabled;
    }

    public entry fun register_shared_prover(
        access: &AccessRegistry,
        pool: &mut SharedProverPool,
        ctx: &TxContext,
    ) {
        let sender = tx_context::sender(ctx);
        access::assert_allowed(access, sender);
        if (!vec_set::contains(&pool.provers, &sender)) {
            vec_set::insert(&mut pool.provers, sender);
        };
    }

    // === Public & Private Org Lists ===

    public entry fun create_list(
        org: &mut Organization,
        name: String,
        is_public: bool,
        ctx: &TxContext,
    ) {
        assert!(has_permission(org, tx_context::sender(ctx), PERM_MANAGE_DETECTION), ENotAuthorized);
        let list_id = org.next_list_id;
        org.next_list_id = list_id + 1;

        let list = RuleList {
            list_id,
            name,
            is_public,
            binary_hashes: vec_set::empty(),
            rule_ids: vec_set::empty(),
        };

        event::emit(ListCreated {
            org_id: object::id(org),
            list_id,
            name: list.name,
            is_public,
        });

        table::add(&mut org.lists, list_id, list);
        let sub = ListSubscription {
            org_id: object::id(org),
            list_id,
        };
        vec_set::insert(&mut org.subscriptions, sub);
    }

    public entry fun add_hash_to_list(
        org: &mut Organization,
        list_id: u64,
        binary_sha256: vector<u8>,
        ctx: &TxContext,
    ) {
        assert!(has_permission(org, tx_context::sender(ctx), PERM_MANAGE_DETECTION), ENotAuthorized);
        assert!(table::contains(&org.lists, list_id), EListNotFound);
        let list = table::borrow_mut(&mut org.lists, list_id);
        if (!vec_set::contains(&list.binary_hashes, &binary_sha256)) {
            vec_set::insert(&mut list.binary_hashes, binary_sha256);
        };
    }

    public entry fun add_rule_to_list(
        org: &mut Organization,
        list_id: u64,
        rule_id: u64,
        ctx: &TxContext,
    ) {
        assert!(has_permission(org, tx_context::sender(ctx), PERM_MANAGE_DETECTION), ENotAuthorized);
        assert!(table::contains(&org.lists, list_id), EListNotFound);
        let list = table::borrow_mut(&mut org.lists, list_id);
        if (!vec_set::contains(&list.rule_ids, &rule_id)) {
            vec_set::insert(&mut list.rule_ids, rule_id);
        };
    }

    public entry fun subscribe_to_list(
        subscriber_org: &mut Organization,
        target_org: &Organization,
        list_id: u64,
        ctx: &TxContext,
    ) {
        assert!(has_permission(subscriber_org, tx_context::sender(ctx), PERM_MANAGE_DETECTION), ENotAuthorized);
        assert!(table::contains(&target_org.lists, list_id), EListNotFound);
        let list = table::borrow(&target_org.lists, list_id);
        let is_own = object::id(subscriber_org) == object::id(target_org);
        assert!(list.is_public || is_own, EListIsPrivate);

        let sub = ListSubscription {
            org_id: object::id(target_org),
            list_id,
        };
        if (!vec_set::contains(&subscriber_org.subscriptions, &sub)) {
            vec_set::insert(&mut subscriber_org.subscriptions, sub);
        };
    }

    // === Read Helpers ===

    public fun is_device_authorized(org: &Organization, device: address): bool {
        vec_set::contains(&org.devices, &device)
    }

    public fun is_admin(org: &Organization, account: address): bool {
        account == org.owner || vec_set::contains(&org.admins, &account)
    }

    public fun group_count(org: &Organization): u64 {
        vector::length(&org.groups)
    }

    public fun member_count(org: &Organization): u64 {
        vector::length(&org.members)
    }

    public fun has_pending_invite(org: &Organization, invite_hash: vector<u8>): bool {
        table::contains(&org.pending_invites, invite_hash)
    }

    public fun pending_invite_count(org: &Organization): u64 {
        org.invite_count
    }

    public fun is_prover_assigned(org: &Organization, prover: address): bool {
        vec_set::contains(&org.provers, &prover)
    }

    public fun list_count(org: &Organization): u64 {
        table::length(&org.lists)
    }

    public fun is_list_public(org: &Organization, list_id: u64): bool {
        assert!(table::contains(&org.lists, list_id), EListNotFound);
        table::borrow(&org.lists, list_id).is_public
    }

    #[test_only]
    public fun init_for_testing(ctx: &mut TxContext) {
        init(ctx);
    }
}
