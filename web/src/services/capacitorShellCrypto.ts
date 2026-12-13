import {
  callAndroidBridge,
  nonEmptyTrimmedString,
  parseBridgeJsonRecord,
} from "@/services/capacitorBridgeCore";

export interface AndroidDeviceIdentity {
  deviceId: string;
  keyAlgorithm: string;
  publicKey: string;
}

export interface AndroidDevicePairingProof {
  deviceId: string;
  keyAlgorithm: string;
  publicKey: string;
  issuedAt: string;
  signature: string;
}

export interface AndroidDeviceAuthSignature {
  deviceId: string;
  signature: string;
}

export function getAndroidDeviceIdentity(): AndroidDeviceIdentity | null {
  return callAndroidBridge((shell) => {
    if (typeof shell.getDeviceIdentity !== "function") {
      return null;
    }
    const body = parseBridgeJsonRecord(shell.getDeviceIdentity());
    if (!body) {
      return null;
    }
    const deviceId = nonEmptyTrimmedString(body.deviceId);
    const keyAlgorithm = nonEmptyTrimmedString(body.keyAlgorithm);
    const publicKey = nonEmptyTrimmedString(body.publicKey);
    if (!deviceId || !keyAlgorithm || !publicKey) {
      return null;
    }
    return { deviceId, keyAlgorithm, publicKey };
  }, null);
}

export function signAndroidDevicePairingProof(
  targetServerDeviceId: string,
  accessMode: "lan" | "gate",
  issuedAt: string,
): AndroidDevicePairingProof | null {
  return callAndroidBridge((shell) => {
    if (typeof shell.signDevicePairingProof !== "function") {
      return null;
    }
    const body = parseBridgeJsonRecord(
      shell.signDevicePairingProof(targetServerDeviceId, accessMode, issuedAt),
    );
    if (!body) {
      return null;
    }
    const deviceId = nonEmptyTrimmedString(body.deviceId);
    const keyAlgorithm = nonEmptyTrimmedString(body.keyAlgorithm);
    const publicKey = nonEmptyTrimmedString(body.publicKey);
    const proofIssuedAt = nonEmptyTrimmedString(body.issuedAt);
    const signature = nonEmptyTrimmedString(body.signature);
    if (!deviceId || !keyAlgorithm || !publicKey || !proofIssuedAt || !signature) {
      return null;
    }
    return { deviceId, keyAlgorithm, publicKey, issuedAt: proofIssuedAt, signature };
  }, null);
}

export function signAndroidDeviceAuthChallenge(
  challengeId: string,
  nonce: string,
  targetServerDeviceId: string,
  accessMode: "lan" | "gate",
): AndroidDeviceAuthSignature | null {
  return callAndroidBridge((shell) => {
    if (typeof shell.signDeviceAuthChallenge !== "function") {
      return null;
    }
    const body = parseBridgeJsonRecord(
      shell.signDeviceAuthChallenge(challengeId, nonce, targetServerDeviceId, accessMode),
    );
    if (!body) {
      return null;
    }
    const deviceId = nonEmptyTrimmedString(body.deviceId);
    const signature = nonEmptyTrimmedString(body.signature);
    if (!deviceId || !signature) {
      return null;
    }
    return { deviceId, signature };
  }, null);
}
