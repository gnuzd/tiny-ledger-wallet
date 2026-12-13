// nexxo-fp: 062fe958
import { api } from './api';

/**
 * Passkey glue. The server speaks the WebAuthn JSON format (base64url strings);
 * navigator.credentials wants ArrayBuffers, so this is the only place that
 * converts between the two.
 */

function b64urlToBuffer(value: string): ArrayBuffer {
	const base64 = value.replace(/-/g, '+').replace(/_/g, '/') + '='.repeat((4 - (value.length % 4)) % 4);
	const binary = atob(base64);
	const bytes = new Uint8Array(binary.length);
	for (let i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i);
	return bytes.buffer;
}

function bufferToB64url(buffer: ArrayBuffer): string {
	let binary = '';
	for (const byte of new Uint8Array(buffer)) binary += String.fromCharCode(byte);
	return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

type CredentialDescriptor = { id: string; type: PublicKeyCredentialType; transports?: AuthenticatorTransport[] };

type CreationOptionsJSON = {
	rp: PublicKeyCredentialRpEntity;
	user: { id: string; name: string; displayName: string };
	challenge: string;
	pubKeyCredParams: PublicKeyCredentialParameters[];
	timeout?: number;
	excludeCredentials?: CredentialDescriptor[];
	authenticatorSelection?: AuthenticatorSelectionCriteria;
	attestation?: AttestationConveyancePreference;
};

type RequestOptionsJSON = {
	challenge: string;
	timeout?: number;
	rpId?: string;
	allowCredentials?: CredentialDescriptor[];
	userVerification?: UserVerificationRequirement;
};

export function passkeysSupported(): boolean {
	return typeof window !== 'undefined' && 'PublicKeyCredential' in window;
}

/** Adds a passkey to the signed-in account. Throws on dismissal. */
export async function registerPasskey(): Promise<void> {
	// webauthn-rs wraps the payload the way `navigator.credentials` expects it.
	const begin = await api<{ challenge_id: string; options: { publicKey: CreationOptionsJSON } }>(
		'/api/auth/passkey/register/begin',
		{ method: 'POST' }
	);
	const options = begin.options.publicKey;

	const publicKey: PublicKeyCredentialCreationOptions = {
		...options,
		challenge: b64urlToBuffer(options.challenge),
		user: { ...options.user, id: b64urlToBuffer(options.user.id) },
		excludeCredentials: options.excludeCredentials?.map((credential) => ({
			...credential,
			id: b64urlToBuffer(credential.id)
		}))
	};

	const credential = (await navigator.credentials.create({
		publicKey
	})) as PublicKeyCredential | null;
	if (!credential) throw new Error('Passkey creation was dismissed.');

	const response = credential.response as AuthenticatorAttestationResponse;
	await api('/api/auth/passkey/register/finish', {
		body: {
			challenge_id: begin.challenge_id,
			credential: {
				id: credential.id,
				rawId: bufferToB64url(credential.rawId),
				type: credential.type,
				response: {
					clientDataJSON: bufferToB64url(response.clientDataJSON),
					attestationObject: bufferToB64url(response.attestationObject),
					transports: response.getTransports?.() ?? []
				}
			}
		}
	});
}

/** Signs in with a passkey already bound to the email. Throws on dismissal. */
export async function signInWithPasskey(email: string): Promise<void> {
	const begin = await api<{ challenge_id: string; options: { publicKey: RequestOptionsJSON } }>(
		'/api/auth/passkey/login/begin',
		{ body: { email } }
	);
	const options = begin.options.publicKey;

	const publicKey: PublicKeyCredentialRequestOptions = {
		...options,
		challenge: b64urlToBuffer(options.challenge),
		allowCredentials: options.allowCredentials?.map((credential) => ({
			...credential,
			id: b64urlToBuffer(credential.id)
		}))
	};

	const credential = (await navigator.credentials.get({ publicKey })) as PublicKeyCredential | null;
	if (!credential) throw new Error('Passkey sign-in was dismissed.');

	const response = credential.response as AuthenticatorAssertionResponse;
	await api('/api/auth/passkey/login/finish', {
		body: {
			challenge_id: begin.challenge_id,
			credential: {
				id: credential.id,
				rawId: bufferToB64url(credential.rawId),
				type: credential.type,
				response: {
					clientDataJSON: bufferToB64url(response.clientDataJSON),
					authenticatorData: bufferToB64url(response.authenticatorData),
					signature: bufferToB64url(response.signature),
					userHandle: response.userHandle ? bufferToB64url(response.userHandle) : null
				}
			}
		}
	});
}
