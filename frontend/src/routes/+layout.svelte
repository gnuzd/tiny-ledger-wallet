<!-- nexxo-fp: 04c7fba1 -->
<script lang="ts">
	import '../app.css';
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { api, type Health } from '#lib/api';
	import { session } from '#lib/session.svelte';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	let ledgerView = $state(false);

	onMount(() => {
		session.refresh().catch(() => {});
		api<Health>('/api/health')
			.then((health) => (ledgerView = !!health.ledger_view))
			.catch(() => {});
	});

	const nav = $derived([
		{ href: '/wallet', label: 'Wallet' },
		{ href: '/settings', label: 'Settings' },
		...(ledgerView ? [{ href: '/ledger', label: 'Ledger' }] : [])
	]);
</script>

<div class="flex min-h-dvh flex-col">
	<header
		class="sticky top-0 z-20 border-b border-line/70 bg-paper/90 backdrop-blur-sm backdrop-saturate-150"
	>
		<div class="mx-auto flex w-full max-w-2xl items-center justify-between px-5 py-3">
			<a href="/" class="flex items-center gap-2 text-sm font-semibold tracking-tight">
				<span
					class="grid size-6 place-items-center rounded-md bg-accent font-mono text-[10px] font-bold text-white"
				>
					TL
				</span>
				Tiny Ledger
			</a>
			{#if session.user}
				<nav class="flex items-center gap-1 text-sm">
					{#each nav as item}
						<a
							href={item.href}
							class="rounded-md px-2.5 py-1.5 {page.url.pathname.startsWith(item.href)
								? 'bg-accent-soft font-semibold text-accent'
								: 'text-muted hover:text-ink'}"
						>
							{item.label}
						</a>
					{/each}
				</nav>
			{/if}
		</div>
	</header>

	<main class="mx-auto w-full max-w-2xl flex-1 px-5 pt-6 pb-16">
		{@render children()}
	</main>

	<footer class="mx-auto w-full max-w-2xl px-5 pb-8 text-xs text-muted">
		Tiny Ledger · built for the Nexxo technical test · integers only, every movement balances
	</footer>
</div>
