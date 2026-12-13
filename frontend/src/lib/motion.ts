// nexxo-fp: 27f65303
/** Transitions are decoration: users who ask for less motion get none. */
export const calm =
	typeof window !== 'undefined' && window.matchMedia('(prefers-reduced-motion: reduce)').matches;

export const pace = (ms: number) => (calm ? 0 : ms);
