import { expect, test } from '@playwright/test';

test('EWS console loads cleanly with zero runtime errors and enforces WalletGate or renders EWS/ZTA/Twin UI', async ({
	page
}) => {
	const pageErrors: string[] = [];
	page.on('pageerror', (err) => pageErrors.push(err.message));

	await page.goto('/ews');
	await page.waitForLoadState('networkidle');

	// If local test wallet mode is active, sign in and verify EWS/ZTA/Twin UI end-to-end
	const quickBtn = page.getByRole('button', { name: /\+ Quick Test Wallet/i });
	if (await quickBtn.isVisible({ timeout: 2000 }).catch(() => false)) {
		await quickBtn.click();
		await expect(page.getByRole('heading', { name: /Early Warning System/i })).toBeVisible();
		await expect(page.getByRole('heading', { name: /Pre-Incident Warnings/i })).toBeVisible();
		await expect(
			page.getByRole('heading', { name: /Zero Trust Endpoint Scoring/i })
		).toBeVisible();

		await page.getByRole('button', { name: /CycloneDX 1\.5 SBOM/i }).click();
		await expect(page.getByText(/CycloneDX 1\.5 Fleet SBOM/i)).toBeVisible();
		await page.getByRole('button', { name: /^Close$/i }).click();

		await page.getByRole('button', { name: /Run Twin Dry-Run/i }).click();
		await expect(page.getByText(/Digital Twin Dry-Run Result/i)).toBeVisible();
	} else {
		// Strict testnet/mainnet WalletGate must block all fleet/EWS data before Slush sign-in
		await expect(page.getByRole('heading', { name: /Connect your Sui Wallet|Thorium/i }).first()).toBeVisible();
		await expect(page.getByText(/Digital Twin Dry-Run Result/i)).toHaveCount(0);
	}

	expect(pageErrors).toEqual([]);
});
