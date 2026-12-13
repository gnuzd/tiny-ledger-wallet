<!-- nexxo-fp: e5ad7042 -->
<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { api, ApiError } from '$lib/api';
	import { session } from '$lib/session.svelte';
	import { passkeysSupported, signInWithPasskey } from '$lib/webauthn';

	let step = $state<'email' | 'code'>('email');
	let email = $state('');
	let code = $state('');
	let devCode = $state<string | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);

	onMount(() => {
		if (session.user) goto('/wallet');
	});

	function fail(e: unknown) {
		error = e instanceof ApiError ? e.message : 'Cannot reach the server. Try again.';
	}

	async function requestCode(event: SubmitEvent) {
		event.preventDefault();
		error = null;
		busy = true;
		try {
			const res = await api<{ delivery: string; dev_code?: string }>('/api/auth/otp/request', {
				body: { email: email.trim() }
			});
			devCode = res.dev_code ?? null;
			step = 'code';
		} catch (e) {
			fail(e);
		} finally {
			busy = false;
		}
	}

	async function verifyCode(event: SubmitEvent) {
		event.preventDefault();
		error = null;
		busy = true;
		try {
			await api('/api/auth/otp/verify', {
				body: { email: email.trim(), code: code.trim() }
			});
			await session.refresh();
			await goto('/wallet');
		} catch (e) {
			fail(e);
		} finally {
			busy = false;
		}
	}

	async function withPasskey() {
		error = null;
		if (!email.trim()) {
			error = 'Enter your email first, so we know which passkey to use.';
			return;
		}
		busy = true;
		try {
			await signInWithPasskey(email.trim());
			await session.refresh();
			await goto('/wallet');
		} catch (e) {
			fail(e);
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>Sign in · Tiny Ledger</title>
</svelte:head>

<section class="pt-6 sm:pt-14">
	<h1 class="font-display text-4xl leading-tight tracking-tight sm:text-5xl">
		Money between people,<br />on a ledger that always balances.
	</h1>
	<p class="mt-4 max-w-md text-sm leading-relaxed text-muted">
		Hold a balance, send it to someone, request it back. Every movement is a double-entry
		transaction, amounts are whole cents, and every retry is idempotent.
	</p>
</section>

<section class="card mt-8 max-w-md p-6">
	<h2 class="text-lg font-semibold">
		{step === 'email' ? 'Sign in or create a wallet' : 'Enter your code'}
	</h2>
	<p class="mt-1 text-sm text-muted">
		{step === 'email'
			? 'No password. We email you a six-digit code.'
			: `Sent to ${email.trim()}.`}
	</p>

	{#if step === 'email'}
		<form class="mt-5 space-y-4" onsubmit={requestCode}>
			<div>
				<label class="label" for="email">Email</label>
				<input
					id="email"
					class="input"
					type="email"
					autocomplete="email"
					required
					placeholder="you@example.com"
					bind:value={email}
				/>
			</div>
			<button class="btn btn-primary w-full" type="submit" disabled={busy}>
				{busy ? 'Sending…' : 'Email me a code'}
			</button>
		</form>

		{#if passkeysSupported()}
			<div class="mt-4 border-t border-line pt-4">
				<button class="btn btn-ghost w-full" type="button" onclick={withPasskey} disabled={busy}>
					Use a passkey instead
				</button>
				<p class="mt-2 text-xs text-muted">
					Works if you added one in Settings. Nothing to type, nothing to leak.
				</p>
			</div>
		{/if}
	{:else}
		<form class="mt-5 space-y-4" onsubmit={verifyCode}>
			<div>
				<label class="label" for="code">Six-digit code</label>
				<input
					id="code"
					class="input amount text-lg tracking-[0.3em]"
					inputmode="numeric"
					autocomplete="one-time-code"
					maxlength="6"
					required
					placeholder="000000"
					bind:value={code}
				/>
			</div>
			{#if devCode}
				<p class="notice">
					Demo build: the code is <span class="amount font-semibold">{devCode}</span>
				</p>
			{/if}
			<button class="btn btn-primary w-full" type="submit" disabled={busy}>
				{busy ? 'Checking…' : 'Sign in'}
			</button>
			<button
				class="w-full text-center text-xs text-muted underline underline-offset-2"
				type="button"
				onclick={() => {
					step = 'email';
					code = '';
				}}
			>
				Use a different email
			</button>
		</form>
	{/if}

	{#if error}<p class="error mt-4">{error}</p>{/if}
</section>
