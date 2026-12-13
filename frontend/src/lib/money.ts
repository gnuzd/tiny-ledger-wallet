// nexxo-fp: 4f163c0d
/**
 * Amounts live as integer minor units everywhere. Strings are parsed by hand so
 * a decimal never touches a float.
 */

export function formatAmount(minor: number): string {
	const sign = minor < 0 ? '-' : '';
	const abs = Math.abs(minor);
	const whole = Math.floor(abs / 100).toLocaleString('en-US');
	const cents = String(abs % 100).padStart(2, '0');
	return `${sign}$${whole}.${cents}`;
}

/** "12.50" or "$12.50" or "12,50"? No: only dot decimals. Returns null if unusable. */
export function parseAmount(input: string): number | null {
	const cleaned = input.trim().replace(/[$,\s]/g, '');
	const match = /^(\d{1,7})(?:\.(\d{1,2}))?$/.exec(cleaned);
	if (!match) return null;
	const minor = Number(match[1]) * 100 + Number((match[2] ?? '0').padEnd(2, '0'));
	return minor > 0 ? minor : null;
}

export function whenLabel(iso: string): string {
	const date = new Date(iso);
	const today = new Date();
	const sameDay = date.toDateString() === today.toDateString();
	return sameDay
		? date.toLocaleTimeString('en-US', { hour: 'numeric', minute: '2-digit' })
		: date.toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
}
