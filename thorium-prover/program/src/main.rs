#![no_main]
sp1_zkvm::entrypoint!(main);

use thorium_core::{attest_and_anonymize, BehaviorRule, BehavioralEvidence};

pub fn main() {
    // Private witness: host behavioral evidence + matched rule from registry.
    let evidence: BehavioralEvidence = sp1_zkvm::io::read::<BehavioralEvidence>();
    let rule: BehaviorRule = sp1_zkvm::io::read::<BehaviorRule>();

    // Deterministic verification, syscall/IP anonymization, and privacy-preserving commitment.
    // Panics inside the zkVM if evidence does not satisfy the rule.
    let report = attest_and_anonymize(&evidence, &rule)
        .expect("behavioral evidence failed rule verification");

    // Commit only the 108-byte PublicAttestation (no hostname, path, private IPs, or raw syscall args).
    sp1_zkvm::io::commit_slice(&report.attestation.to_canonical_bytes());
}
