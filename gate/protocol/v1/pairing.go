package v1

const (
	GrantCookiePrefix     = "conflua_grant_"
	ClaimCookieName       = "conflua_claim"
	GrantMaxAgeSeconds    = 15552000
	PairingTTLSeconds     = 120
	MaxPairingTTLSeconds  = 180
	ClaimMemoryTTLSeconds = 60
)

type AccessState string

const (
	AccessAuthorized AccessState = "authorized"
	AccessUnpaired   AccessState = "unpaired"
	AccessRevoked    AccessState = "revoked"
	AccessOffline    AccessState = "offline"
)

type AccessResponse struct {
	State          AccessState `json:"state"`
	ServerDeviceID string      `json:"serverDeviceId"`
}

type CreatePairingRequest struct {
	DeviceLabel         string `json:"deviceLabel"`
	ClientDeviceID      string `json:"clientDeviceId,omitempty"`
	ClientKeyAlgorithm  string `json:"clientKeyAlgorithm,omitempty"`
	ClientPublicKey     string `json:"clientPublicKey,omitempty"`
	ClientProof         string `json:"clientProof,omitempty"`
	ClientProofIssuedAt string `json:"clientProofIssuedAt,omitempty"`
}

type PairingStatus string

const (
	PairingPending  PairingStatus = "pending"
	PairingApproved PairingStatus = "approved"
	PairingRejected PairingStatus = "rejected"
	PairingExpired  PairingStatus = "expired"
	PairingOffline  PairingStatus = "offline"
)

type PairingTicket struct {
	RequestID      string        `json:"requestId"`
	ServerDeviceID string        `json:"serverDeviceId"`
	ConfirmCode    string        `json:"confirmCode"`
	Status         PairingStatus `json:"status"`
	ExpiresAt      string        `json:"expiresAt"`
}

type ClaimPairingResponse struct {
	Status         string `json:"status"`
	ServerDeviceID string `json:"serverDeviceId"`
	GrantID        string `json:"grantId"`
}

type DeviceAuthChallengeRequest struct {
	ClientDeviceID string `json:"clientDeviceId"`
}

type DeviceAuthChallengeResponse struct {
	ChallengeID    string `json:"challengeId"`
	Nonce          string `json:"nonce"`
	ServerDeviceID string `json:"serverDeviceId"`
	ExpiresAt      string `json:"expiresAt"`
}

type DeviceAuthExchangeRequest struct {
	ChallengeID    string `json:"challengeId"`
	ClientDeviceID string `json:"clientDeviceId"`
	Signature      string `json:"signature"`
}

type DeviceAuthExchangeResponse struct {
	Status         string `json:"status"`
	ServerDeviceID string `json:"serverDeviceId"`
	GrantID        string `json:"grantId"`
}
