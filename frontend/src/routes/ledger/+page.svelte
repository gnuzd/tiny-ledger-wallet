<!-- nexxo-fp: 83b0906d -->
<script lang="ts">
	import { api, ledgerAll, type Health, type LedgerTransaction } from '#lib/api';
	import { formatAmount, whenLabel } from '#lib/money';
	import { pace } from '#lib/motion';
	import { session } from '#lib/session.svelte';
	import { fly } from 'svelte/transition';

	const flows = [
		{ value: 'all', label: 'All flows' },
		{ value: 'transfer', label: 'Transfers' },
		{ value: 'link_wallet', label: 'Link paid from wallet' },
		{ value: 'link_card', label: 'Link paid by card' },
		{ value: 'topup', label: 'Card top-ups' },
		{ value: 'demo_credit', label: 'Demo credit' }
	];

	let enabled = $state(false);
	let items = $state<LedgerTransaction[]>([]);
	let flow = $state('all');
	let search = $state('');
	let live = $state(false);
	let error = $state('');
	let loaded = $state(false);

	const shown = $derived(
		items.filter(
			(t) =>
				!search.trim() ||
				t.entries.some((leg) => leg.account.toLowerCase().includes(search.trim().toLowerCase()))
		)
	);

	async function load(wanted: string) {
		const result = await ledgerAll(wanted === 'all' ? undefined : wanted);
		items = result.items;
		loaded = true;
	}

	// Reloads on filter change and keeps a live tail open, so the page updates
	// while someone is paying.
	$effect(() => {
		const wanted = flow;
		if (!session.user) return;

		let cancelled = false;
		let source: EventSource | undefined;

		(async () => {
			try {
				const health = await api<Health>('/api/health');
				enabled = !!health.ledger_view;
				if (!enabled || cancelled) return;
				await load(wanted);
				if (cancelled) return;
				source = new EventSource('/api/events?scope=all');
				source.addEventListener('open', () => (live = true));
				source.addEventListener('error', () => (live = false));
				source.addEventListener('entry', () => {
					load(wanted).catch((e: Error) => (error = e.message));
				});
			} catch (e) {
				if (!cancelled) error = (e as Error).message;
			}
		})();

		return () => {
			cancelled = true;
			source?.close();
			live = false;
		};
	});
</script>

<svelte:head><title>Ledger · Tiny Ledger</title></svelte:head>

{#if !session.user}
	<div class="card p-6">
		<h1 class="font-display text-2xl">The ledger</h1>
		<p class="mt-2 text-sm text-muted">
			<a class="underline" href="/signin">Sign in</a> to read every transaction, both sides at once.
		</p>
	</div>
{:else if !enabled}
	<div class="card p-6">
		<h1 class="font-display text-2xl">The ledger</h1>
		<p class="mt-2 text-sm text-muted">
			The ledger browser is not enabled on this deployment. Set <code>LEDGER_VIEW=true</code> to
			serve it.
		</p>
	</div>
{:else}
	<section class="mb-5">
		<div class="flex items-baseline justify-between">
			<h1 class="font-display text-3xl">The ledger</h1>
			<span class="flex items-center gap-1.5 text-xs text-muted" aria-live="polite">
				<span
					class="size-1.5 rounded-full {live ? 'bg-accent' : 'bg-line'}"
					class:animate-pulse={live}
				></span>
				{live ? 'live' : 'paused'}
			</span>
		</div>
		<p class="mt-1 text-sm text-muted">
			Every movement, both legs. The two columns always cancel out.
		</p>
	</section>

	<div class="mb-4 flex flex-wrap items-center gap-2">
		<select class="input w-auto" bind:value={flow} aria-label="Flow">
			{#each flows as option (option.value)}
				<option value={option.value}>{option.label}</option>
			{/each}
		</select>
		<input
			class="input w-auto flex-1"
			placeholder="Filter by handle"
			bind:value={search}
			aria-label="Filter by handle"
		/>
	</div>

	{#if error}
		<p class="error mb-4">{error}</p>
	{/if}

	{#if loaded && shown.length === 0}
		<div class="card p-6 text-sm text-muted">No transactions match that filter yet.</div>
	{:else}
		<div class="card divide-y divide-line">
			{#each shown as txn (txn.id)}
				<article
					class="px-4 py-3"
					in:fly={{ y: -6, duration: pace(200) }}
				>
					<header class="flex items-center gap-2 text-xs text-muted">
						<span class="amount whitespace-nowrap">{whenLabel(txn.created_at)}</span>
						<span class="chip bg-accent-soft text-accent">{txn.kind.replace(/_/g, ' ')}</span>
						{#if txn.memo && txn.memo !== txn.kind.replace(/_/g, ' ')}
							<span class="truncate">{txn.memo}</span>
						{/if}
						<span class="ml-auto font-mono text-[10px] opacity-60">{txn.id.slice(0, 8)}</span>
					</header>
					<div class="mt-2 space-y-1">
						{#each txn.entries as leg (leg.account)}
							<div class="flex items-baseline justify-between text-sm">
								<span class="font-mono text-xs">{leg.account}</span>
								<span
									class="amount font-medium whitespace-nowrap"
									class:text-accent={leg.amount_minor > 0}
									class:text-muted={leg.amount_minor < 0}
								>
									{leg.amount_minor > 0 ? '+' : ''}{formatAmount(leg.amount_minor)}
								</span>
							</div>
						{/each}
					</div>
					{#if txn.sum_minor !== 0}
						<p class="mt-2 text-xs text-danger">Legs do not sum to zero: {txn.sum_minor}</p>
					{/if}
				</article>
			{/each}
		</div>
	{/if}
{/if}
