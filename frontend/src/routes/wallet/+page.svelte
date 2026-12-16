<!-- nexxo-fp: 6c7d819c -->
<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import {
		ApiError,
		api,
		type LedgerItem,
		type PaymentLink,
		type TransferResult
	} from '#lib/api';
	import { formatAmount, parseAmount, whenLabel } from '#lib/money';
	import { pace } from '#lib/motion';
	import { session } from '#lib/session.svelte';
	import { fade, fly, scale } from 'svelte/transition';

	type Mode = 'send' | 'topup' | 'request' | null;

	const keys = {
		send: crypto.randomUUID(),
		topup: crypto.randomUUID()
	};

	let mode = $state<Mode>(null);
	let activity = $state<LedgerItem[]>([]);
	let links = $state<PaymentLink[]>([]);
	let stripeEnabled = $state(false);
	let demoFunding = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	let sendTo = $state('');
	let sendAmount = $state('');
	let sendMemo = $state('');
	let topupAmount = $state('');
	let linkAmount = $state('');
	let linkMemo = $state('');
	let createdLink = $state<PaymentLink | null>(null);

	function fail(e: unknown) {
		error = e instanceof ApiError ? e.message : 'Cannot reach the server. Try again.';
	}

	async function load() {
		await session.refresh();
		const [ledger, list] = await Promise.all([
			api<{ items: LedgerItem[] }>('/api/ledger'),
			api<{ items: PaymentLink[] }>('/api/links')
		]);
		activity = ledger.items;
		links = list.items;
	}

	onMount(async () => {
		await session.refresh().catch(() => {});
		if (!session.user) {
			await goto('/');
			return;
		}
		const health = await api<{ stripe: boolean; email: string }>('/api/health').catch(
			() => ({ stripe: false, email: 'dev' })
		);
		stripeEnabled = health.stripe;
		demoFunding = health.email === 'dev';
		await load().catch(fail);

		const params = page.url.searchParams;
		const topup = params.get('topup');
		if (topup === 'done') {
			const sessionId = params.get('session_id');
			if (sessionId) {
				try {
					const res = await api<{ status: string }>('/api/topups/sync', {
						body: { session_id: sessionId }
					});
					notice = res.status === 'paid' ? 'Top-up complete.' : 'Payment is still processing.';
					await load();
				} catch (e) {
					fail(e);
				}
			}
			history.replaceState({}, '', '/wallet');
		} else if (topup === 'cancelled') {
			notice = 'Top-up cancelled.';
			history.replaceState({}, '', '/wallet');
		}
	});

	// The server pushes once per new entry, so a payer finishing on another
	// device shows up here without a refresh or a poll interval.
	$effect(() => {
		if (!session.user) return;
		const live = new EventSource('/api/events');
		live.addEventListener('entry', () => load().catch(() => {}));
		return () => live.close();
	});

	function open(next: Mode) {
		mode = mode === next ? null : next;
		error = null;
		notice = null;
	}

	async function send(event: SubmitEvent) {
		event.preventDefault();
		error = null;
		const amount = parseAmount(sendAmount);
		if (!amount) {
			error = 'Enter an amount like 12.50.';
			return;
		}
		busy = true;
		try {
			await api<TransferResult>('/api/transfers', {
				body: {
					to_email: sendTo.trim(),
					amount_minor: amount,
					memo: sendMemo.trim() || null
				},
				idempotencyKey: keys.send
			});
			keys.send = crypto.randomUUID();
			notice = `Sent ${formatAmount(amount)}.`;
			sendTo = '';
			sendAmount = '';
			sendMemo = '';
			mode = null;
			await load();
		} catch (e) {
			fail(e);
		} finally {
			busy = false;
		}
	}

	async function addMoney(event: SubmitEvent) {
		event.preventDefault();
		if (!stripeEnabled) {
			await demoMoney();
			return;
		}
		error = null;
		const amount = parseAmount(topupAmount);
		if (!amount) {
			error = 'Enter an amount like 25.00.';
			return;
		}
		busy = true;
		try {
			const res = await api<{ checkout_url: string }>('/api/topups', {
				body: { amount_minor: amount }
			});
			window.location.href = res.checkout_url;
		} catch (e) {
			fail(e);
			busy = false;
		}
	}

	/** Demo funding works even with Stripe configured, because sign-in is in demo mode. */
	async function demoMoney() {
		error = null;
		const amount = parseAmount(topupAmount);
		if (!amount) {
			error = 'Enter an amount like 25.00.';
			return;
		}
		busy = true;
		try {
			await api('/api/dev/credit', {
				body: { amount_minor: amount },
				idempotencyKey: keys.topup
			});
			keys.topup = crypto.randomUUID();
			notice = `Added ${formatAmount(amount)} of demo money.`;
			topupAmount = '';
			mode = null;
			await load();
		} catch (e) {
			fail(e);
		} finally {
			busy = false;
		}
	}

	async function requestLink(event: SubmitEvent) {
		event.preventDefault();
		error = null;
		const amount = parseAmount(linkAmount);
		if (!amount) {
			error = 'Enter an amount like 40.00.';
			return;
		}
		busy = true;
		createdLink = null;
		try {
			createdLink = await api<PaymentLink>('/api/links', {
				body: { amount_minor: amount, memo: linkMemo.trim() || null }
			});
			linkAmount = '';
			linkMemo = '';
			await load();
		} catch (e) {
			fail(e);
		} finally {
			busy = false;
		}
	}

	async function copy(link: PaymentLink) {
		try {
			await navigator.clipboard.writeText(link.url);
			notice = 'Link copied.';
		} catch {
			notice = link.url;
		}
	}

	function describe(item: LedgerItem): string {
		switch (item.kind) {
			case 'transfer':
				return item.direction === 'in'
					? `From @${item.counterparty ?? 'someone'}`
					: `To @${item.counterparty ?? 'someone'}`;
			case 'dev_credit':
				return 'Demo top-up';
			case 'stripe_topup':
				return 'Card top-up';
			case 'link_wallet':
				return item.direction === 'in' ? 'Payment link paid' : 'Paid a payment link';
			case 'stripe_payment':
				return 'Card payment';
			default:
				return item.kind;
		}
	}
</script>

<svelte:head>
	<title>Wallet · Tiny Ledger</title>
</svelte:head>

{#if session.me?.user}
	<section class="card p-6">
		<p class="text-xs font-semibold tracking-[0.08em] text-muted uppercase">Available balance</p>
		<p class="amount mt-1 font-display text-5xl tracking-tight">
			{formatAmount(session.me.balance_minor)}
		</p>
		<p class="mt-1 text-xs text-muted">@{session.me.user.handle} · {session.me.currency}</p>

		<div class="mt-6 grid grid-cols-3 gap-2">
			<button
				class="btn btn-primary whitespace-nowrap px-2"
				onclick={() => open('send')}
				aria-expanded={mode === 'send'}
			>
				Send
			</button>
			<button
				class="btn btn-ghost whitespace-nowrap px-2"
				onclick={() => open('topup')}
				aria-expanded={mode === 'topup'}
			>
				Add money
			</button>
			<button
				class="btn btn-ghost whitespace-nowrap px-2"
				onclick={() => open('request')}
				aria-expanded={mode === 'request'}
			>
				Request
			</button>
		</div>
	</section>

	{#if mode}
		<section class="card mt-4 p-6">
			<div class="flex items-start justify-between">
				<h2 class="text-base font-semibold">
					{mode === 'send' ? 'Send money' : mode === 'topup' ? 'Add money' : 'Request money'}
				</h2>
				<button class="text-xs text-muted underline underline-offset-2" onclick={() => (mode = null)}>
					Close
				</button>
			</div>

			{#if mode === 'send'}
				<form class="mt-4 space-y-4" onsubmit={send}>
					<div>
						<label class="label" for="send-to">Recipient email</label>
						<input
							id="send-to"
							class="input"
							type="email"
							required
							placeholder="friend@example.com"
							bind:value={sendTo}
						/>
					</div>
					<div class="grid grid-cols-2 gap-3">
						<div>
							<label class="label" for="send-amount">Amount</label>
							<input
								id="send-amount"
								class="input amount"
								inputmode="decimal"
								required
								placeholder="0.00"
								bind:value={sendAmount}
							/>
						</div>
						<div>
							<label class="label" for="send-memo">Note (optional)</label>
							<input id="send-memo" class="input" maxlength="140" placeholder="For lunch" bind:value={sendMemo} />
						</div>
					</div>
					<button class="btn btn-primary w-full" type="submit" disabled={busy}>
						{busy ? 'Sending…' : 'Send'}
					</button>
				</form>
			{:else if mode === 'topup'}
				<form class="mt-4 space-y-4" onsubmit={addMoney}>
					<div>
						<label class="label" for="topup-amount">Amount</label>
						<input
							id="topup-amount"
							class="input amount"
							inputmode="decimal"
							required
							placeholder="25.00"
							bind:value={topupAmount}
						/>
						<p class="mt-2 text-xs text-muted">
							{stripeEnabled
								? 'You will finish on Stripe Checkout. Test card 4242 4242 4242 4242.'
								: 'No Stripe key configured on this deployment, so this adds demo money instead.'}
						</p>
					</div>
					<button class="btn btn-primary w-full" type="submit" disabled={busy}>
						{busy ? 'Working…' : stripeEnabled ? 'Continue to checkout' : 'Add demo money'}
					</button>
					{#if stripeEnabled && demoFunding}
						<button class="btn btn-ghost w-full" type="button" onclick={demoMoney} disabled={busy}>
							Add demo money
						</button>
					{/if}
				</form>
			{:else}
				<form class="mt-4 space-y-4" onsubmit={requestLink}>
					<div class="grid grid-cols-2 gap-3">
						<div>
							<label class="label" for="link-amount">Amount</label>
							<input
								id="link-amount"
								class="input amount"
								inputmode="decimal"
								required
								placeholder="40.00"
								bind:value={linkAmount}
							/>
						</div>
						<div>
							<label class="label" for="link-memo">What for (optional)</label>
							<input
								id="link-memo"
								class="input"
								maxlength="140"
								placeholder="Dinner on Friday"
								bind:value={linkMemo}
							/>
						</div>
					</div>
					<button class="btn btn-primary w-full" type="submit" disabled={busy}>
						{busy ? 'Creating…' : 'Create a payment link'}
					</button>
				</form>
				{#if createdLink}
					<div class="notice mt-4">
						<p class="font-medium">Link ready</p>
						<p class="amount mt-1 break-all text-xs">{createdLink.url}</p>
						<button class="mt-2 text-xs font-semibold underline underline-offset-2" onclick={() => copy(createdLink!)}>
							Copy link
						</button>
					</div>
				{/if}
			{/if}

			{#if error}<p class="error mt-4">{error}</p>{/if}
		</section>
	{/if}

	{#if !mode && error}
		<p class="mt-4 error">{error}</p>
	{:else if !mode && notice}
		{#key notice}
			<p class="mt-4 notice flex items-center gap-2">
				<span class="tick" in:scale={{ duration: pace(200), start: 0.4 }} aria-hidden="true">✓</span>
				{notice}
			</p>
		{/key}
	{/if}

	<section class="mt-10">
		<h2 class="text-xs font-semibold tracking-[0.08em] text-muted uppercase">Activity</h2>
		{#if activity.length === 0}
			<p class="mt-3 text-sm text-muted">Nothing yet. Add money or receive a transfer.</p>
		{:else}
			<ul class="card mt-3 divide-y divide-line px-5">
				{#each activity as item (item.entry_id)}
					<li
						class="flex items-baseline justify-between gap-4 py-3"
						in:fly={{ y: -6, duration: pace(180) }}
					>
						<div class="min-w-0">
							<p class="truncate text-sm font-medium">{describe(item)}</p>
							<p class="mt-0.5 truncate text-xs text-muted">
								{item.memo ? `${item.memo} · ` : ''}{whenLabel(item.created_at)}
							</p>
						</div>
						<p
							class="amount shrink-0 text-sm font-semibold whitespace-nowrap {item.amount_minor > 0
								? 'text-accent'
								: 'text-ink'}"
						>
							{item.amount_minor > 0 ? '+' : ''}{formatAmount(item.amount_minor)}
						</p>
					</li>
				{/each}
			</ul>
		{/if}
	</section>

	<section class="mt-10">
		<h2 class="text-xs font-semibold tracking-[0.08em] text-muted uppercase">Payment requests</h2>
		{#if links.length === 0}
			<p class="mt-3 text-sm text-muted">No requests yet. Create one from the Request button.</p>
		{:else}
			<ul class="card mt-3 divide-y divide-line px-5">
				{#each links as link (link.slug)}
					<li class="flex items-center justify-between gap-3 py-3">
						<div class="min-w-0">
							<p class="truncate text-sm font-medium">{link.memo || 'Payment request'}</p>
							<p class="truncate text-xs text-muted">/pay/{link.slug} · {whenLabel(link.created_at ?? '')}</p>
						</div>
						<div class="flex shrink-0 items-center gap-2">
							<span class="amount text-sm">{formatAmount(link.amount_minor)}</span>
							{#key link.status}
								<span
									class="chip {link.status === 'open'
										? 'bg-accent-soft text-accent'
										: link.status === 'paid'
											? 'bg-line text-muted'
											: 'bg-danger-soft text-danger'}"
									transition:fade={{ duration: pace(150) }}
								>
									{link.status}
								</span>
							{/key}
							{#if link.status === 'open'}
								<button class="btn btn-ghost btn-small" onclick={() => copy(link)}>Copy</button>
							{/if}
						</div>
					</li>
				{/each}
			</ul>
		{/if}
	</section>
{:else}
	<p class="text-sm text-muted">Signing in…</p>
{/if}
