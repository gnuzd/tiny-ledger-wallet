// nexxo-fp: 1da5fee4
import { api, type Me } from './api';

/**
 * One shared session. `me.user` is null when signed out — the server answers
 * 200 either way, so a signed-out visit is not an error.
 */
class Session {
	me = $state<Me | null>(null);
	loaded = $state(false);

	get user() {
		return this.me?.user ?? null;
	}

	async refresh(): Promise<void> {
		this.me = await api<Me>('/api/me');
		this.loaded = true;
	}

	async signOut(): Promise<void> {
		await api('/api/auth/logout', { method: 'POST' });
		this.me = null;
	}
}

export const session = new Session();
