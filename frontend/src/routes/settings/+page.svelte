<!-- nexxo-fp: 0dae19fe -->
<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { ApiError } from '#lib/api';
	import { session } from '#lib/session.svelte';
	import { passkeysSupported, registerPasskey } from '#lib/webauthn';

	let busy = $state(false);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	onMount(async () => {
		await session.refresh().catch(() => {});
		if (!session.user) await goto('/');
	});

	async function addPasskey() {
		error = null;
		notice = null;
		busy = true;
		try {
			await registerPasskey();
			await session.refresh();
			notice = 'Passkey added. Next time you can sign in with it.';
		} catch (e) {
			error =
				e instanceof ApiError
					? e.message
					: e instanceof Error && e.name === 'NotAllowedError'
						? 'Passkey creation was dismissed.'
						: 'Could not add a passkey on this device.';
		} finally {
			busy = false;
		}
	}

	async function signOut() {
		await session.signOut();
		await goto('/');
	}
</script>

<svelte:head>
	<title>Settings · Tiny Ledger</title>
</svelte:head>

{#if session.me?.user}
	<h1 class="font-display text-3xl tracking-tight">Settings</h1>

	<section class="card mt-6 p-5">
		<h2 class="text-xs font-semibold tracking-[0.08em] text-muted uppercase">Account</h2>
		<dl class="mt-3 space-y-2 text-sm">
			<div class="flex justify-between gap-4">
				<dt class="text-muted">Email</dt>
				<dd class="truncate">{session.me.user.email}</dd>
			</div>
			<div class="flex justify-between gap-4">
				<dt class="text-muted">Handle</dt>
				<dd>@{session.me.user.handle}</dd>
			</div>
		</dl>
	</section>

	<section class="card mt-4 p-5">
		<h2 class="text-xs font-semibold tracking-[0.08em] text-muted uppercase">Passkeys</h2>
		<p class="mt-3 text-sm text-muted">
			A passkey replaces the emailed code with a key that stays on your device. The server only
			stores a public key, so a database leak cannot be replayed to sign in.
		</p>
		{#if session.me.has_passkey}
			<p class="notice mt-3">This account already has a passkey. Add another device if you like.</p>
		{/if}
		{#if passkeysSupported()}
			<button class="btn btn-ghost mt-4" onclick={addPasskey} disabled={busy}>
				{busy ? 'Waiting for your device…' : 'Add a passkey'}
			</button>
		{:else}
			<p class="mt-3 text-sm text-muted">This browser does not support passkeys.</p>
		{/if}
		{#if notice}<p class="notice mt-3">{notice}</p>{/if}
		{#if error}<p class="error mt-3">{error}</p>{/if}
	</section>

	<section class="card mt-4 p-5">
		<h2 class="text-xs font-semibold tracking-[0.08em] text-muted uppercase">Session</h2>
		<p class="mt-3 text-sm text-muted">
			You are signed in with a server-side session cookie: HttpOnly, SameSite=Lax, Secure in
			production. Signing out deletes it on the server.
		</p>
		<button class="btn btn-ghost mt-4" onclick={signOut}>Sign out</button>
	</section>
{:else}
	<p class="text-sm text-muted">Signing in…</p>
{/if}
