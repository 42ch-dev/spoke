//! Agreed-capability negotiation rules shared by both peers (mirror of the
//! TS `core/session.ts` negotiation helpers).

use super::error::CoreError;

/// Intersection (agreed subset) of two hosts' capability lists, in local
/// order (mirror of the TS `negotiatedCapabilities`). One family, no
/// aliasing — a legacy flag carries no authority here, so `spoke-cognition`
/// appears only when both sides declare it.
pub fn negotiated_capabilities(local: &[String], remote: &[String]) -> Vec<String> {
    local
        .iter()
        .filter(|cap| remote.iter().any(|advertised| advertised == *cap))
        .cloned()
        .collect()
}

/// The agreed subset a session may be opened with: the intersection narrowed
/// to a non-empty set. An empty intersection fails the handshake closed on
/// the responder instead of inventing a capability neither side declared.
pub fn require_negotiated_capabilities(
    local: &[String],
    remote: &[String],
) -> Result<Vec<String>, CoreError> {
    let negotiated = negotiated_capabilities(local, remote);
    if negotiated.is_empty() {
        return Err(CoreError::HandshakeFailed {
            reason: "negotiated capabilities empty: local and remote manifests share no capability"
                .to_string(),
        });
    }
    Ok(negotiated)
}

/// The signed snapshot set a dialer may bind: non-empty and a subset of its
/// own computed intersection. Returns the signed set so the caller binds the
/// peer's value instead of recomputing it.
pub fn require_signed_negotiated_capabilities(
    signed: &[String],
    local: &[String],
    remote: &[String],
) -> Result<Vec<String>, CoreError> {
    if signed.is_empty() {
        return Err(CoreError::HandshakeFailed {
            reason: "signed negotiated capabilities empty".to_string(),
        });
    }
    let agreed = negotiated_capabilities(local, remote);
    if let Some(capability) = signed.iter().find(|cap| !agreed.contains(cap)) {
        return Err(CoreError::HandshakeFailed {
            reason: format!("signed capability {capability} was not negotiated"),
        });
    }
    let spoke_connect = crate::core::CAPABILITY_SPOKE_CONNECT;
    if local.iter().any(|cap| cap == spoke_connect)
        && remote.iter().any(|cap| cap == spoke_connect)
        && !signed.iter().any(|cap| cap == spoke_connect)
    {
        return Err(CoreError::HandshakeFailed {
            reason: "signed capability set omits spoke-connect declared by both peers".to_string(),
        });
    }
    Ok(signed.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    #[test]
    fn negotiated_capabilities_is_the_local_order_intersection() {
        assert_eq!(
            negotiated_capabilities(
                &caps(&["spoke-baseline", "l2-computable"]),
                &caps(&["spoke-baseline"]),
            ),
            caps(&["spoke-baseline"])
        );
        assert!(negotiated_capabilities(&caps(&["l2-computable"]), &caps(&["spoke-baseline"]))
            .is_empty());
    }

    #[test]
    fn require_negotiated_capabilities_rejects_an_empty_intersection() {
        let error = require_negotiated_capabilities(
            &caps(&["l2-computable"]),
            &caps(&["spoke-baseline"]),
        )
        .expect_err("empty intersection must fail the handshake");
        assert!(matches!(error, CoreError::HandshakeFailed { .. }));
        assert_eq!(
            require_negotiated_capabilities(
                &caps(&["spoke-baseline", "l2-computable"]),
                &caps(&["spoke-baseline"]),
            )
            .expect("non-empty intersection"),
            caps(&["spoke-baseline"])
        );
    }

    #[test]
    fn require_signed_negotiated_capabilities_rejects_empty_and_foreign_members() {
        assert_eq!(
            require_signed_negotiated_capabilities(
                &caps(&["spoke-baseline"]),
                &caps(&["spoke-baseline", "spoke-knowledge"]),
                &caps(&["spoke-baseline"]),
            )
            .expect("signed set is a negotiated subset"),
            caps(&["spoke-baseline"])
        );
        assert!(matches!(
            require_signed_negotiated_capabilities(
                &[],
                &caps(&["spoke-baseline"]),
                &caps(&["spoke-baseline"]),
            ),
            Err(CoreError::HandshakeFailed { .. })
        ));
        assert!(matches!(
            require_signed_negotiated_capabilities(
                &caps(&["spoke-baseline", "l2-computable"]),
                &caps(&["spoke-baseline"]),
                &caps(&["spoke-baseline"]),
            ),
            Err(CoreError::HandshakeFailed { .. })
        ));
    }

    #[test]
    fn require_signed_negotiated_capabilities_binds_a_smaller_signed_set() {
        let bound = require_signed_negotiated_capabilities(
            &caps(&["spoke-baseline"]),
            &caps(&["spoke-baseline", "l2-computable"]),
            &caps(&["spoke-baseline", "l2-computable"]),
        )
        .expect("signed subset binds");
        assert_eq!(bound, caps(&["spoke-baseline"]));
        assert!(!crate::core::dispatch_allowed("compute", &bound));
        assert!(crate::core::dispatch_allowed("check", &bound));
    }

    #[test]
    fn require_signed_negotiated_capabilities_rejects_a_missing_spoke_connect() {
        assert!(matches!(
            require_signed_negotiated_capabilities(
                &caps(&["spoke-baseline"]),
                &caps(&["spoke-connect", "spoke-baseline"]),
                &caps(&["spoke-connect", "spoke-baseline"]),
            ),
            Err(CoreError::HandshakeFailed { .. })
        ));
    }
}
