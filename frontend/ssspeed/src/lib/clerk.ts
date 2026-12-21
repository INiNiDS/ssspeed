import type { Clerk } from '@clerk/clerk-js';

export const API_BASE = 'https://ssspeed.ininids.in.rs';

let clerk: Clerk | null = null;
let initPromise: Promise<Clerk | null> | null = null;
let authFetchInstalled = false;

export function getClerk(): Clerk | null {
	return clerk;
}

export function isSignedIn(): boolean {
	return !!clerk?.user;
}

export function initClerk(onChange: () => void): Promise<Clerk | null> {
	if (clerk) {
		onChange();
		return Promise.resolve(clerk);
	}
	if (!initPromise) {
		initPromise = (async () => {
			const pk =
				import.meta.env.VITE_CLERK_PUBLISHABLE_KEY ??
				import.meta.env.PUBLIC_CLERK_PUBLISHABLE_KEY;
			if (!pk) return null;
			const [{ Clerk: ClerkCtor }, { ui }] = await Promise.all([
				import('@clerk/clerk-js'),
				import('@clerk/ui')
			]);
			const instance = new ClerkCtor(pk);
			// clerk-js v6 is headless by default: without the UI constructor
			// openSignIn()/mountUserButton() throw "not loaded with Ui components".
			await instance.load({ ui: { ClerkUI: ui.ClerkUI } });
			clerk = instance;
			instance.addListener(() => onChange());
			onChange();
			return instance;
		})();
	}
	return initPromise;
}

export async function getToken(): Promise<string | null> {
	if (!clerk?.session) return null;
	return clerk.session.getToken();
}

export function openSignIn(): void {
	clerk?.openSignIn();
}

export function installAuthFetch(): void {
	if (authFetchInstalled || typeof window === 'undefined') return;
	authFetchInstalled = true;
	const original = window.fetch.bind(window);
	window.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
		const url =
			typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
		if (!url.startsWith(API_BASE)) return original(input, init);
		try {
			const token = await getToken();
			if (!token) return original(input, init);
			const headers = new Headers(
				init?.headers ?? (input instanceof Request ? input.headers : undefined)
			);
			headers.set('Authorization', `Bearer ${token}`);
			return original(input, { ...init, headers });
		} catch {
			return original(input, init);
		}
	};
}
