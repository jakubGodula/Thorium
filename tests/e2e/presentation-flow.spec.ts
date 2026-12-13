import { test, expect } from '@playwright/test';
import deployed from '../../src/lib/deployed.json' with { type: 'json' };

const OWNER_ADDR = process.env.SUI_OWNER_ADDR ?? '0xdeb1ae5be69aaa53591381fbf799232bf350ceed8875a2875a53a07675caa583';
const RESPONDER_ADDR = '0xb8034537cae14572bb14f77956144eea14fc4d42748a74aa12b02c1a3223efb3';
const INVESTIGATOR_ADDR = '0x2f7c38f68fee0d99cf33cd5d5e6323a24014399bf997b1cfba1e5e7f81204a89';
const ONCHAIN_ORG_ID = '0x9437a8dc587708b2930619ae0193aa8abf89a241891d60591b5bf37696089248';
const SUI_TX_DIGEST = process.env.SUI_TX_DIGEST ?? 'DrRLVjtJgXf6oFRAxtDRyJzs5ntCuMo5QjuVsR6zGHD';

/**
 * Full automated UI presentation & E2E verification.
 *
 * Prerequisite: start the seeded demo in another terminal:
 *   ./demo/record_walkthrough.sh --auto-seed
 *
 * Run headless (CI):
 *   bun run test:e2e
 *
 * Run headed with slow-motion for live non-technical presentation / video recording:
 *   bun run test:e2e:present
 */
test('Thorium full presentation flow: Wallet Gate -> Owner SOC -> IAM -> Community Investigator Anonymization', async ({
	page
}) => {
	// 1. Wallet Gate — verify zero data leakage before authentication
	await page.goto('/');
	await expect(page.getByRole('heading', { name: /Connect your Sui Wallet/i })).toBeVisible();

	// 2. Sign in with Quick Test Wallet, then switch to seeded Org Owner via Wallet Switcher
	await page.getByRole('button', { name: /\+ Quick Test Wallet/i }).click();
	await page.locator('.ws-trigger').click();
	await page.getByRole('button', { name: /\+ Add Test Wallet/i }).click();
	await page.getByPlaceholder(/Label/i).fill('Org Owner');
	await page.getByPlaceholder(/Optional 0x/i).fill(OWNER_ADDR);
	await page.getByRole('button', { name: /Create & Switch/i }).click();

	// Verify Org Switcher shows Acme Defense Corp
	await expect(page.locator('.org-select')).toBeVisible();
	await expect(page.locator('.org-select')).toContainText('Acme Defense Corp');

	// 3. Incidents & Cases — inspect critical eBPF LSM block and process lineage
	await page.getByRole('link', { name: /Incidents & Cases/i }).click();
	await expect(page).toHaveURL(/\/incidents/);

	// 4. SIEM Threat Hunt — Owner sees full unredacted hostname, user, and path
	await page.getByRole('link', { name: /SIEM Threat Hunt/i }).click();
	await expect(page).toHaveURL(/\/threats/);
	await expect(page.locator('body')).toContainText('prod-alma10-01');

	// 5. Endpoints — Owner sees enrolled AlmaLinux 10 host
	await page.getByRole('link', { name: /Endpoints/i }).click();
	await expect(page).toHaveURL(/\/nodes/);
	await expect(page.locator('body')).toContainText('prod-alma10-01');

	// 6. On-Chain Org & Bulk Invites (/config) — show Sui devnet packageId & GlobalRegistry
	await page.getByRole('link', { name: /Org & Bulk Invites/i }).click();
	await expect(page).toHaveURL(/\/config/);
	await expect(page.locator('body')).toContainText(deployed.packageId);

	// 7. On-Chain Threat Intel & GlobalRegistry (/registries) — show live Sui devnet registry & zkVM attestations
	await page.getByRole('link', { name: /Threat Intel & Lists/i }).click();
	await expect(page).toHaveURL(/\/registries/);
	await expect(page.locator('body')).toContainText(/GlobalRegistry|0x/i);

	// 8. Organization & IAM — click through all 4 governance tabs
	await page.getByRole('link', { name: /Organization & IAM/i }).click();
	await expect(page).toHaveURL(/\/org/);

	await page.getByRole('button', { name: /Users & investigators/i }).click();
	await expect(page.locator('body')).toContainText('Community Investigators');

	await page.getByRole('button', { name: /Group policy engine/i }).click();
	await expect(page.locator('body')).toContainText('ANONYMIZED');

	await page.getByRole('button', { name: /Audit log/i }).click();
	await expect(page.locator('body')).toContainText('org.create');
	await expect(page.locator('body')).toContainText('device.enroll');

	// 8b. Switch to SOC Responder — verify full telemetry & live response, but NO /org IAM management
	await page.locator('.ws-trigger').click();
	await page.getByRole('button', { name: /\+ Add Test Wallet/i }).click();
	await page.getByPlaceholder(/Label/i).fill('SOC Responder');
	await page.getByPlaceholder(/Optional 0x/i).fill(RESPONDER_ADDR);
	await page.getByRole('button', { name: /Create & Switch/i }).click();
	await expect(page.locator('.role-badge')).toContainText('SOC Responders');
	await expect(page.getByRole('link', { name: /Organization & IAM/i })).toHaveCount(0);
	await expect(page.getByRole('link', { name: /^Endpoints/i })).toBeVisible();

	// 9. Switch to Community Investigator — verify server-side anonymization & RBAC lockouts
	await page.locator('.ws-trigger').click();
	await page.getByRole('button', { name: /\+ Add Test Wallet/i }).click();
	await page.getByPlaceholder(/Label/i).fill('Community Investigator');
	await page.getByPlaceholder(/Optional 0x/i).fill(INVESTIGATOR_ADDR);
	await page.getByRole('button', { name: /Create & Switch/i }).click();

	// Verify Amber Anonymized Investigator Banner is visible
	await expect(page.locator('.anon-banner')).toBeVisible();
	await expect(page.locator('.anon-banner')).toContainText('Anonymized Investigator Mode');

	// Verify restricted nav links are hidden
	await expect(page.getByRole('link', { name: /^Endpoints/i })).toHaveCount(0);
	await expect(page.getByRole('link', { name: /Organization & IAM/i })).toHaveCount(0);

	// Navigate to SIEM Threat Hunt and prove internal hostname & IP are redacted
	await page.getByRole('link', { name: /SIEM Threat Hunt/i }).click();
	await expect(page.locator('body')).toContainText('node-');
	await expect(page.locator('body')).not.toContainText('prod-alma10-01');
	await expect(page.locator('body')).not.toContainText('10.20.30.42');

	// 10. Open SuiScan Devnet to display the live on-chain create_org transaction & Organization object
	await page.goto(`https://suiscan.xyz/devnet/tx/${SUI_TX_DIGEST}`, { waitUntil: 'domcontentloaded' });
	await page.waitForTimeout(4500);
	await page.goto(`https://suiscan.xyz/devnet/object/${ONCHAIN_ORG_ID}`, { waitUntil: 'domcontentloaded' });
	await page.waitForTimeout(4500);
});

