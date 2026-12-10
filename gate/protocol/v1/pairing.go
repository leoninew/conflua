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
	State      AccessState `json:"state"`
	InstanceID string      `json:"instanceId"`
}

type CreatePairingRequest struct {
	DeviceLabel string `json:"deviceLabel"`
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
	RequestID   string        `json:"requestId"`
	InstanceID  string        `json:"instanceId"`
	ConfirmCode string        `json:"confirmCode"`
	Status      PairingStatus `json:"status"`
	ExpiresAt   string        `json:"expiresAt"`
}

type ClaimPairingResponse struct {
	Status     string `json:"status"`
	InstanceID string `json:"instanceId"`
	GrantID    string `json:"grantId"`
}
