#[test_only]
module thorium::thorium_tests {
    use std::hash;
    use std::string;
    use std::vector;
    use sui::test_scenario;
    use thorium::access::{Self, AccessAdminCap, AccessRegistry};
    use thorium::org::{Self, Organization, SharedProverPool};
    use thorium::registry::{Self, GlobalRegistry};
    use thorium::verifier;

    #[test]
    fun test_org_invite_only_enrollment_and_lists() {
        let admin = @0xA;
        let delegated_admin = @0xAD;
        let investigator = @0xC1;
        let device = @0xD1;
        let prover = @0xF1;

        let mut scenario = test_scenario::begin(admin);
        {
            access::init_for_testing(test_scenario::ctx(&mut scenario));
            org::init_for_testing(test_scenario::ctx(&mut scenario));
        };

        test_scenario::next_tx(&mut scenario, admin);
        {
            let access_reg = test_scenario::take_shared<AccessRegistry>(&scenario);
            org::create_org(&access_reg, string::utf8(b"Acme Sec"), test_scenario::ctx(&mut scenario));
            test_scenario::return_shared(access_reg);
        };

        // Owner adds a delegated admin
        test_scenario::next_tx(&mut scenario, admin);
        {
            let mut organization = test_scenario::take_shared<Organization>(&scenario);
            assert!(org::group_count(&organization) == 4, 0);
            org::add_admin(&mut organization, delegated_admin, test_scenario::ctx(&mut scenario));
            assert!(org::is_admin(&organization, delegated_admin), 1);
            test_scenario::return_shared(organization);
        };

        // Delegated admin creates a device invite, a community investigator invite (group 4), prover, and lists
        let secret_token = b"thor_inv_secret_token_001";
        let invite_hash = hash::sha2_256(secret_token);
        let inv_user_token = b"thor_usr_community_001";
        let inv_user_hash = hash::sha2_256(inv_user_token);

        test_scenario::next_tx(&mut scenario, delegated_admin);
        {
            let mut organization = test_scenario::take_shared<Organization>(&scenario);

            org::create_invite(&mut organization, invite_hash, 0, test_scenario::ctx(&mut scenario));
            assert!(org::pending_invite_count(&organization) == 1, 2);

            org::create_member_invite(&mut organization, 4, inv_user_hash, 0, test_scenario::ctx(&mut scenario));

            org::assign_prover(&mut organization, prover, test_scenario::ctx(&mut scenario));
            assert!(org::is_prover_assigned(&organization, prover), 3);

            org::create_list(&mut organization, string::utf8(b"Public Blocklist"), true, test_scenario::ctx(&mut scenario));
            org::create_list(&mut organization, string::utf8(b"Internal Private"), false, test_scenario::ctx(&mut scenario));
            assert!(org::list_count(&organization) == 2, 4);
            assert!(org::is_list_public(&organization, 1), 5);
            assert!(!org::is_list_public(&organization, 2), 6);

            org::add_hash_to_list(
                &mut organization,
                1,
                x"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                test_scenario::ctx(&mut scenario),
            );

            test_scenario::return_shared(organization);
        };

        // Community investigator redeems user invite and gets anonymized_only == true
        test_scenario::next_tx(&mut scenario, investigator);
        {
            let mut organization = test_scenario::take_shared<Organization>(&scenario);
            org::accept_member_invite(&mut organization, inv_user_token, test_scenario::ctx(&mut scenario));
            assert!(org::member_count(&organization) == 1, 7);
            let (mask, anon) = org::effective_permissions(&organization, investigator);
            assert!(anon, 8);
            assert!(mask == 0x03, 9);
            test_scenario::return_shared(organization);
        };

        // Endpoint redeems the secret invite preimage to enroll itself
        test_scenario::next_tx(&mut scenario, device);
        {
            let mut organization = test_scenario::take_shared<Organization>(&scenario);
            org::enroll_with_invite(
                &mut organization,
                secret_token,
                device,
                test_scenario::ctx(&mut scenario),
            );
            assert!(org::is_device_authorized(&organization, device), 10);
            assert!(org::pending_invite_count(&organization) == 0, 11);
            test_scenario::return_shared(organization);
        };

        test_scenario::next_tx(&mut scenario, admin);
        {
            let pool = test_scenario::take_shared<SharedProverPool>(&scenario);
            test_scenario::return_shared(pool);
        };

        test_scenario::end(scenario);
    }

    #[test]
    #[expected_failure(abort_code = org::EInvalidPolicy)]
    fun test_anonymized_group_cannot_grant_live_response() {
        let admin = @0xA;
        let mut scenario = test_scenario::begin(admin);
        {
            access::init_for_testing(test_scenario::ctx(&mut scenario));
        };

        test_scenario::next_tx(&mut scenario, admin);
        {
            let access_reg = test_scenario::take_shared<AccessRegistry>(&scenario);
            org::create_org(&access_reg, string::utf8(b"Policy Guard Org"), test_scenario::ctx(&mut scenario));
            test_scenario::return_shared(access_reg);
        };

        test_scenario::next_tx(&mut scenario, admin);
        {
            let mut organization = test_scenario::take_shared<Organization>(&scenario);
            // Attempting to create an anonymized_only group with PERM_LIVE_RESPONSE (0x08) must abort
            org::upsert_group_policy(
                &mut organization,
                0,
                string::utf8(b"Bad Anon Group"),
                true,
                0x09,
                test_scenario::ctx(&mut scenario),
            );
            test_scenario::return_shared(organization);
        };

        test_scenario::end(scenario);
    }

    #[test]
    #[expected_failure(abort_code = org::EInvalidInvite)]
    fun test_uninvited_endpoint_cannot_enroll() {
        let admin = @0xA;
        let attacker_device = @0xDEAD;

        let mut scenario = test_scenario::begin(admin);
        {
            access::init_for_testing(test_scenario::ctx(&mut scenario));
        };

        test_scenario::next_tx(&mut scenario, admin);
        {
            let access_reg = test_scenario::take_shared<AccessRegistry>(&scenario);
            org::create_org(&access_reg, string::utf8(b"Locked Org"), test_scenario::ctx(&mut scenario));
            test_scenario::return_shared(access_reg);
        };

        test_scenario::next_tx(&mut scenario, attacker_device);
        {
            let mut organization = test_scenario::take_shared<Organization>(&scenario);
            org::enroll_with_invite(
                &mut organization,
                b"forged_token_without_admin_invite",
                attacker_device,
                test_scenario::ctx(&mut scenario),
            );
            test_scenario::return_shared(organization);
        };

        test_scenario::end(scenario);
    }

    #[test]
    fun test_bulk_unique_single_use_invites() {
        let admin = @0xA;
        let dev1 = @0xD1;
        let dev2 = @0xD2;

        let mut scenario = test_scenario::begin(admin);
        {
            access::init_for_testing(test_scenario::ctx(&mut scenario));
        };

        test_scenario::next_tx(&mut scenario, admin);
        {
            let access_reg = test_scenario::take_shared<AccessRegistry>(&scenario);
            org::create_org(&access_reg, string::utf8(b"Bulk Fleet Org"), test_scenario::ctx(&mut scenario));
            test_scenario::return_shared(access_reg);
        };

        let tok1 = b"thor_inv_bulk_unique_01";
        let tok2 = b"thor_inv_bulk_unique_02";
        let tok3 = b"thor_inv_bulk_unique_03";

        test_scenario::next_tx(&mut scenario, admin);
        {
            let mut organization = test_scenario::take_shared<Organization>(&scenario);

            let mut batch = vector::empty<vector<u8>>();
            vector::push_back(&mut batch, hash::sha2_256(tok1));
            vector::push_back(&mut batch, hash::sha2_256(tok2));
            vector::push_back(&mut batch, hash::sha2_256(tok3));

            org::create_invites_bulk(&mut organization, batch, 0, test_scenario::ctx(&mut scenario));
            assert!(org::pending_invite_count(&organization) == 3, 20);

            test_scenario::return_shared(organization);
        };

        test_scenario::next_tx(&mut scenario, dev1);
        {
            let mut organization = test_scenario::take_shared<Organization>(&scenario);
            org::enroll_with_invite(&mut organization, tok1, dev1, test_scenario::ctx(&mut scenario));
            org::enroll_with_invite(&mut organization, tok2, dev2, test_scenario::ctx(&mut scenario));
            assert!(org::is_device_authorized(&organization, dev1), 21);
            assert!(org::is_device_authorized(&organization, dev2), 22);
            assert!(org::pending_invite_count(&organization) == 1, 23);
            test_scenario::return_shared(organization);
        };

        test_scenario::end(scenario);
    }

    #[test]
    #[expected_failure(abort_code = org::EInviteAlreadyExists)]
    fun test_bulk_duplicate_invite_hash_rejected() {
        let admin = @0xA;
        let mut scenario = test_scenario::begin(admin);
        {
            access::init_for_testing(test_scenario::ctx(&mut scenario));
        };

        test_scenario::next_tx(&mut scenario, admin);
        {
            let access_reg = test_scenario::take_shared<AccessRegistry>(&scenario);
            org::create_org(&access_reg, string::utf8(b"Dup Check Org"), test_scenario::ctx(&mut scenario));
            test_scenario::return_shared(access_reg);
        };

        test_scenario::next_tx(&mut scenario, admin);
        {
            let mut organization = test_scenario::take_shared<Organization>(&scenario);

            let dup_hash = hash::sha2_256(b"thor_inv_same_code");
            let mut batch = vector::empty<vector<u8>>();
            vector::push_back(&mut batch, dup_hash);
            vector::push_back(&mut batch, dup_hash);

            org::create_invites_bulk(&mut organization, batch, 0, test_scenario::ctx(&mut scenario));

            test_scenario::return_shared(organization);
        };

        test_scenario::end(scenario);
    }

    #[test]
    #[expected_failure(abort_code = org::EInvalidInvite)]
    fun test_single_use_invite_cannot_be_reused() {
        let admin = @0xA;
        let dev1 = @0xD1;
        let dev2 = @0xD2;

        let mut scenario = test_scenario::begin(admin);
        {
            access::init_for_testing(test_scenario::ctx(&mut scenario));
        };

        test_scenario::next_tx(&mut scenario, admin);
        {
            let access_reg = test_scenario::take_shared<AccessRegistry>(&scenario);
            org::create_org(&access_reg, string::utf8(b"Single Use Org"), test_scenario::ctx(&mut scenario));
            test_scenario::return_shared(access_reg);
        };

        let tok = b"thor_inv_one_shot";
        test_scenario::next_tx(&mut scenario, admin);
        {
            let mut organization = test_scenario::take_shared<Organization>(&scenario);
            org::create_invite(&mut organization, hash::sha2_256(tok), 0, test_scenario::ctx(&mut scenario));
            test_scenario::return_shared(organization);
        };

        test_scenario::next_tx(&mut scenario, dev1);
        {
            let mut organization = test_scenario::take_shared<Organization>(&scenario);
            org::enroll_with_invite(&mut organization, tok, dev1, test_scenario::ctx(&mut scenario));
            org::enroll_with_invite(&mut organization, tok, dev2, test_scenario::ctx(&mut scenario));
            test_scenario::return_shared(organization);
        };

        test_scenario::end(scenario);
    }

    #[test]
    fun test_registry_and_canonical_attestation_parsing() {
        let admin = @0xA;
        let mut scenario = test_scenario::begin(admin);
        {
            access::init_for_testing(test_scenario::ctx(&mut scenario));
            registry::init_for_testing(test_scenario::ctx(&mut scenario));
        };

        test_scenario::next_tx(&mut scenario, admin);
        {
            let access_reg = test_scenario::take_shared<AccessRegistry>(&scenario);
            let mut reg = test_scenario::take_shared<GlobalRegistry>(&scenario);
            registry::register_behavior(
                &access_reg,
                &mut reg,
                7,
                string::utf8(b"Hidden Dropper"),
                string::utf8(b"Detects execve + ptrace from /tmp"),
                9,
                test_scenario::ctx(&mut scenario),
            );
            registry::publish_blocking_rule(
                &access_reg,
                &mut reg,
                7,
                string::utf8(b"Block Dropper Hash"),
                x"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                test_scenario::ctx(&mut scenario),
            );
            assert!(registry::rule_count(&reg) == 1, 0);
            test_scenario::return_shared(reg);
            test_scenario::return_shared(access_reg);
        };

        let mut bytes = vector::empty<u8>();
        let mut i = 0;
        while (i < 32) { vector::push_back(&mut bytes, 0xAA); i = i + 1; };
        vector::push_back(&mut bytes, 0);
        vector::push_back(&mut bytes, 0);
        vector::push_back(&mut bytes, 0);
        vector::push_back(&mut bytes, 42);
        let mut j = 0;
        while (j < 32) { vector::push_back(&mut bytes, 0xCC); j = j + 1; };
        let mut k = 0;
        while (k < 32) { vector::push_back(&mut bytes, 0xDD); k = k + 1; };
        vector::push_back(&mut bytes, 0);
        vector::push_back(&mut bytes, 0);
        vector::push_back(&mut bytes, 0);
        vector::push_back(&mut bytes, 3);
        vector::push_back(&mut bytes, 0);
        vector::push_back(&mut bytes, 0);
        vector::push_back(&mut bytes, 0x4E);
        vector::push_back(&mut bytes, 0x20);

        let (bin_hash, pid, commit, nullifier, cap_mask, epoch_day) =
            verifier::parse_public_attestation(&bytes);
        assert!(vector::length(&bin_hash) == 32, 1);
        assert!(pid == 42, 2);
        assert!(*vector::borrow(&commit, 0) == 0xCC, 3);
        assert!(*vector::borrow(&nullifier, 0) == 0xDD, 4);
        assert!(cap_mask == 3, 5);
        assert!(epoch_day == 20000, 6);

        test_scenario::end(scenario);
    }

    #[test]
    fun test_access_allowlist_add_and_remove() {
        let admin = @0xA;
        let allowed_user = @0xB;
        let stranger = @0xC;

        let mut scenario = test_scenario::begin(admin);
        {
            access::init_for_testing(test_scenario::ctx(&mut scenario));
        };

        test_scenario::next_tx(&mut scenario, admin);
        {
            let mut access_reg = test_scenario::take_shared<AccessRegistry>(&scenario);
            let cap = test_scenario::take_from_sender<AccessAdminCap>(&scenario);

            assert!(access::is_allowed(&access_reg, admin), 100);
            assert!(!access::is_allowed(&access_reg, allowed_user), 101);
            assert!(!access::is_allowed(&access_reg, stranger), 102);

            access::add_address(&mut access_reg, &cap, allowed_user);
            assert!(access::is_allowed(&access_reg, allowed_user), 103);
            assert!(access::allowed_count(&access_reg) == 2, 104);

            test_scenario::return_to_sender(&scenario, cap);
            test_scenario::return_shared(access_reg);
        };

        // Allowlisted user can create an org
        test_scenario::next_tx(&mut scenario, allowed_user);
        {
            let access_reg = test_scenario::take_shared<AccessRegistry>(&scenario);
            org::create_org(&access_reg, string::utf8(b"Allowed Org"), test_scenario::ctx(&mut scenario));
            test_scenario::return_shared(access_reg);
        };

        // Admin removes allowed_user
        test_scenario::next_tx(&mut scenario, admin);
        {
            let mut access_reg = test_scenario::take_shared<AccessRegistry>(&scenario);
            let cap = test_scenario::take_from_sender<AccessAdminCap>(&scenario);
            access::remove_address(&mut access_reg, &cap, allowed_user);
            assert!(!access::is_allowed(&access_reg, allowed_user), 105);
            test_scenario::return_to_sender(&scenario, cap);
            test_scenario::return_shared(access_reg);
        };

        test_scenario::end(scenario);
    }

    #[test]
    #[expected_failure(abort_code = access::ENotAllowlisted)]
    fun test_non_allowlisted_cannot_create_org() {
        let admin = @0xA;
        let stranger = @0xC;

        let mut scenario = test_scenario::begin(admin);
        {
            access::init_for_testing(test_scenario::ctx(&mut scenario));
        };

        test_scenario::next_tx(&mut scenario, stranger);
        {
            let access_reg = test_scenario::take_shared<AccessRegistry>(&scenario);
            org::create_org(&access_reg, string::utf8(b"Unauthorized Org"), test_scenario::ctx(&mut scenario));
            test_scenario::return_shared(access_reg);
        };

        test_scenario::end(scenario);
    }
}
