// nexxo-fp: 18ad0c12
import { expect, test, type Page } from '@playwright/test';

const stamp = Date.now();

/** Walks the OTP form. Assumes the deployment runs with OTP_ECHO (the demo). */
async function signIn(page: Page, email: string) {
	await page.goto('/');
	await page.getByLabel('Email').fill(email);
	await page.getByRole('button', { name: 'Email me a code' }).click();
	const notice = await page.locator('.notice').first().textContent();
	const code = notice?.match(/\d{6}/)?.[0];
	if (!code) throw new Error(`no dev code in: ${notice}`);
	await page.getByLabel('Six-digit code').fill(code);
	await page.getByRole('button', { name: 'Sign in', exact: true }).click();
	await expect(page).toHaveURL(/\/wallet/);
	await expect(page.getByText('Available balance')).toBeVisible();
}

async function balance(page: Page): Promise<string> {
	return (await page.locator('section.card p.font-display').first().textContent())?.trim() ?? '';
}

/** The balance arrives after the API round trip, so poll rather than peek. */
async function expectBalance(page: Page, wanted: string) {
	await expect.poll(() => balance(page), { timeout: 10_000 }).toBe(wanted);
}

test('two people move money and settle a payment link', async ({ browser }) => {
	const alice = await browser.newContext();
	const bob = await browser.newContext();
	const a = await alice.newPage();
	const b = await bob.newPage();

	const aliceEmail = `alice-${stamp}@example.com`;
	const bobEmail = `bob-${stamp}@example.com`;

	await signIn(a, aliceEmail);
	await signIn(b, bobEmail);
	await expectBalance(a, '$0.00');

	// Top up without Stripe: the demo funding account is the counterparty.
	await a.getByRole('button', { name: 'Add money' }).click();
	await a.getByLabel('Amount').fill('50.00');
	await a.getByRole('button', { name: 'Add demo money' }).click();
	await expect(a.getByText('Added $50.00 of demo money.')).toBeVisible();
	await expectBalance(a, '$50.00');

	// Send 12.50 with a note.
	await a.getByRole('button', { name: 'Send' }).click();
	await a.getByLabel('Recipient email').fill(bobEmail);
	await a.getByLabel('Amount').fill('12.50');
	await a.getByLabel('Note (optional)').fill('coffee');
	await a.locator('form').getByRole('button', { name: 'Send' }).click();
	await expect(a.getByText('Sent $12.50.')).toBeVisible();
	await expectBalance(a, '$37.50');

	await b.reload();
	await expectBalance(b, '$12.50');
	await expect(b.getByText('From @')).toBeVisible();

	// Alice requests 7.00, Bob pays it from his wallet.
	await a.getByRole('button', { name: 'Request' }).click();
	await a.getByLabel('Amount').fill('7.00');
	await a.getByLabel('What for (optional)').fill('sandwich');
	await a.getByRole('button', { name: 'Create a payment link' }).click();
	const url = (await a.locator('.notice .amount').textContent()) ?? '';
	const slug = url.split('/pay/')[1]?.trim();
	expect(slug).toBeTruthy();

	await b.goto(`/pay/${slug}`);
	await expect(b.getByText('$7.00')).toBeVisible();
	await b.getByRole('button', { name: 'Pay from your wallet' }).click();
	await expect(b.getByText('Paid in full')).toBeVisible();

	// No navigation: the live feed pushes Bob's payment into Alice's open wallet.
	await expect(a.locator('.chip', { hasText: 'paid' })).toBeVisible({ timeout: 15_000 });
	await expectBalance(a, '$44.50');
	await b.goto('/wallet');
	await expectBalance(b, '$5.50');

	// A paid link cannot be paid twice: no pay buttons are offered.
	await b.goto(`/pay/${slug}`);
	await expect(b.getByText('Paid in full')).toBeVisible();
	await expect(b.getByRole('button', { name: 'Pay from your wallet' })).toHaveCount(0);

	await alice.close();
	await bob.close();
});

test('a passkey is added and used to sign in', async ({ browser, baseURL }) => {
	// HTTPS-only? No: WebAuthn accepts http://localhost as a secure context.
	expect(baseURL).toContain('localhost');

	const context = await browser.newContext();
	const page = await context.newPage();

	const cdp = await context.newCDPSession(page);
	await cdp.send('WebAuthn.enable');
	await cdp.send('WebAuthn.addVirtualAuthenticator', {
		options: {
			protocol: 'ctap2',
			transport: 'internal',
			hasResidentKey: true,
			hasUserVerification: true,
			isUserVerified: true,
			automaticPresenceSimulation: true
		}
	});

	const email = `passkey-${stamp}@example.com`;
	await signIn(page, email);

	await page.goto('/settings');
	await page.getByRole('button', { name: 'Add a passkey' }).click();
	await expect(page.getByText('Passkey added.')).toBeVisible({ timeout: 20_000 });

	await page.getByRole('button', { name: 'Sign out' }).click();
	await expect(page).toHaveURL(/\/$/);

	await page.getByLabel('Email').fill(email);
	await page.getByRole('button', { name: 'Use a passkey instead' }).click();
	await expect(page).toHaveURL(/\/wallet/, { timeout: 20_000 });
	await expect(page.getByText('Available balance')).toBeVisible();

	await context.close();
});
