<!-- nexxo-fp: 836d4caf -->
<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { ApiError, api, type PublicLink } from '#lib/api';
	import { formatAmount } from '#lib/money';
	import { pace } from '#lib/motion';
	import { session } from '#lib/session.svelte';
	import { scale } from 'svelte/transition';

	const slug = page.params.slug;

	let link = $state<PublicLink | null>(null);
	let stripeEnabled = $state(false);
	let busy = $state<'wallet' | 'card' | null>(null);
	let paid = $state(false);
	let confirming = $state(false);
	let returned = $state(false);
	let error = $state<string | null>(null);
	let missing = $state(false);

	const payKey = crypto.randomUUID();

	async function load() {
		try {
			link = await api<PublicLink>(`/api/public/links/${slug}`);
			paid = link.status === 'paid';
		} catch (e) {
			if (e instanceof ApiError && e.status === 404) missing = true;
			else error = 'Cannot reach the server. Try again.';
		}
	}

	onMount(async () => {
		await session.refresh().catch(() => {});
		await load();
		stripeEnabled = await api<{ stripe: boolean }>('/api/health')
			.then((h) => h.stripe)
			.catch(() => false);
		const sessionId = page.url.searchParams.get('session_id');
		if (sessionId || page.url.searchParams.get('paid') === '1') {
			history.replaceState({}, '', `/pay/${slug}`);
		}
		if (sessionId) await settleCard(sessionId);
	});

	// Stripe sends the payer back before its webhook has to have landed. Ask the
	// server to confirm the session, then show what the link actually is.
	async function settleCard(sessionId: string) {
		confirming = true;
		await api(`/api/public/links/${slug}/pay/card/sync`, {
			method: 'POST',
			body: { session_id: sessionId }
		}).catch(() => {});
		confirming = false;
		returned = true;
		await load();
	}

	async function payWithWallet() {
		busy = 'wallet';
		error = null;
		try {
			await api(`/api/public/links/${slug}/pay/wallet`, {
				method: 'POST',
				idempotencyKey: payKey
			});
			paid = true;
			await session.refresh().catch(() => {});
			await load();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Cannot reach the server. Try again.';
		} finally {
			busy = null;
		}
	}

	async function payByCard() {
		busy = 'card';
		error = null;
		try {
			const res = await api<{ checkout_url: string }>(`/api/public/links/${slug}/pay/card`, {
				method: 'POST'
			});
			window.location.href = res.checkout_url;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Cannot reach the server. Try again.';
			busy = null;
		}
	}
</script>

<svelte:head>
	<title>Payment request · Tiny Ledger</title>
</svelte:head>

{#if missing}
	<h1 class="font-display text-3xl tracking-tight">No such payment link</h1>
	<p class="mt-3 text-sm text-muted">The link may have been mistyped, or the request was removed.</p>
{:else if link}
	<div class="mx-auto max-w-md">
		<p class="text-xs font-semibold tracking-[0.08em] text-muted uppercase">Payment request</p>
		<p class="amount mt-2 font-display text-5xl tracking-tight">
			{formatAmount(link.amount_minor)}
		</p>
		<p class="mt-2 text-sm text-muted">
			{link.memo || 'No note'} · from @{link.owner_handle}
		</p>

		{#if confirming}
			<div class="card mt-6 p-6">
				<p class="text-lg font-semibold">Confirming your card payment…</p>
				<p class="mt-1 text-sm text-muted">Stripe took the money. The ledger entry lands in a moment.</p>
			</div>
		{:else if paid}
			<div class="card mt-6 p-6">
				<p class="flex items-center gap-2 text-lg font-semibold text-accent">
					<span class="tick" in:scale={{ duration: pace(240), start: 0.4 }} aria-hidden="true">✓</span>
					Paid in full
				</p>
				<p class="mt-1 text-sm text-muted">
					@{link.owner_handle} has the money. Both sides have the entry.
				</p>
			</div>
		{:else if link.status !== 'open'}
			<div class="card mt-6 p-6">
				<p class="text-lg font-semibold">This request is closed</p>
				<p class="mt-1 text-sm text-muted">Status: {link.status}.</p>
			</div>
		{:else if returned}
			<div class="card mt-6 p-6">
				<p class="text-lg font-semibold">Card payment not confirmed yet</p>
				<p class="mt-1 text-sm text-muted">
					Stripe has not reported it as paid. Refresh in a minute; nothing was charged twice.
				</p>
			</div>
		{:else}
			<div class="card mt-6 space-y-3 p-5">
				{#if session.user}
					<button class="btn btn-primary w-full" onclick={payWithWallet} disabled={busy !== null}>
						{busy === 'wallet' ? 'Paying…' : 'Pay from your wallet'}
					</button>
				{:else}
					<a class="btn btn-primary w-full" href="/">Sign in and pay from your wallet</a>
				{/if}
				{#if stripeEnabled}
					<button class="btn btn-ghost w-full" onclick={payByCard} disabled={busy !== null}>
						{busy === 'card' ? 'Opening checkout…' : 'Pay by card'}
					</button>
				{:else}
					<p class="text-center text-xs text-muted">
						Card payments are off on this deployment: no Stripe key is set.
					</p>
				{/if}
			</div>
		{/if}

		{#if error}<p class="error mt-4">{error}</p>{/if}
	</div>
{:else}
	<p class="text-sm text-muted">Loading…</p>
{/if}
