// nexxo-fp: 962519e8
/** Thin fetch wrapper: JSON in, JSON out, errors as ApiError. */

export class ApiError extends Error {
	constructor(
		readonly status: number,
		readonly code: string,
		message: string
	) {
		super(message);
		this.name = 'ApiError';
	}
}

type RequestOptions = {
	method?: string;
	body?: unknown;
	idempotencyKey?: string;
	signal?: AbortSignal;
};

export async function api<T>(path: string, opts: RequestOptions = {}): Promise<T> {
	const headers: Record<string, string> = {};
	let body: string | undefined;
	if (opts.body !== undefined) {
		headers['content-type'] = 'application/json';
		body = JSON.stringify(opts.body);
	}
	if (opts.idempotencyKey) headers['idempotency-key'] = opts.idempotencyKey;

	const res = await fetch(path, {
		method: opts.method ?? (body ? 'POST' : 'GET'),
		headers,
		body,
		credentials: 'same-origin',
		signal: opts.signal
	});

	const text = await res.text();
	const data = text ? JSON.parse(text) : undefined;
	if (!res.ok) {
		const err = data?.error ?? {};
		throw new ApiError(res.status, err.code ?? 'internal', err.message ?? 'Something went wrong.');
	}
	return data as T;
}

export type User = { id: string; email: string; handle: string };

export type Me = {
	user: User;
	currency: string;
	balance_minor: number;
	has_passkey: boolean;
};

export type LedgerItem = {
	entry_id: number;
	transaction_id: string;
	kind: string;
	direction: 'in' | 'out';
	amount_minor: number;
	currency: string;
	memo: string | null;
	counterparty: string | null;
	created_at: string;
};

export type TransferResult = { transaction_id: string; balance_minor: number };

export type LinkStatus = 'open' | 'paid' | 'cancelled';

export type PaymentLink = {
	slug: string;
	url: string;
	amount_minor: number;
	currency: string;
	memo: string | null;
	status: LinkStatus;
	created_at?: string;
	paid_at?: string | null;
};

export type PublicLink = {
	slug: string;
	memo: string | null;
	amount_minor: number;
	currency: string;
	status: LinkStatus;
	owner_handle: string;
};

export type Health = { ok: boolean; stripe: boolean; email: string; ledger_view?: boolean };

export type LedgerLeg = { account: string; amount_minor: number };

export type LedgerTransaction = {
	id: string;
	kind: string;
	memo: string;
	created_at: string;
	entries: LedgerLeg[];
	sum_minor: number;
};

/** Every transaction with both legs, for the demo-only ledger browser. */
export function ledgerAll(kind?: string): Promise<{ items: LedgerTransaction[] }> {
	return api(`/api/ledger/all${kind ? `?kind=${encodeURIComponent(kind)}` : ''}`);
}
