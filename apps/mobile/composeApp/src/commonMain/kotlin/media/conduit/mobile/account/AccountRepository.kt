package media.conduit.mobile.account

import media.conduit.mobile.foundation.ServerEndpoint
import io.ktor.http.Url
import kotlinx.coroutines.CancellationException

sealed interface AccountStatus {
    data object Loading : AccountStatus
    data class SignedOut(
        val authentication: AuthenticationConfiguration,
        val error: String? = null,
    ) : AccountStatus
    data class SignedIn(
        val session: StoredSession,
        val bootstrap: BootstrapResponse,
        val cached: Boolean = false,
    ) : AccountStatus
    data class RecoveryCodes(
        val codes: List<String>,
        val signedIn: SignedIn,
    ) : AccountStatus
    data class Error(val message: String) : AccountStatus
}

/** A pending TV sign-in together with the PKCE verifier that proves this device started it. */
class TvPairing(val request: TvAuthStart, val verifier: String)

class AccountRepository(
    private val api: ConduitApi,
    private val vault: SessionVault,
) {
    fun cachedAccount(serverBaseUrl: String): AccountStatus.SignedIn? =
        vault.cachedAccount(serverBaseUrl)?.also { api.session = it.session }

    /** Caches the account for offline use. Callers have already stored the session itself. */
    private suspend fun saveSignedIn(session: StoredSession, bootstrap: BootstrapResponse): AccountStatus.SignedIn {
        api.session = session
        vault.saveBootstrap(session, bootstrap)
        return AccountStatus.SignedIn(refreshExpiry(session), bootstrap)
    }

    /**
     * Saves the expiry the server reports now, since it extends sessions that are in use.
     * Runs after each successful restore and periodically while the app stays open.
     * A failure keeps the previous expiry: only a 401 signs the user out.
     */
    suspend fun refreshExpiry(session: StoredSession): StoredSession {
        return try {
            val expiresAt = api.sessionExpiry(session.serverBaseUrl, session.token) ?: return session
            val refreshed = session.copy(expiresAt = expiresAt)
            // The user may have signed out or switched accounts during the request.
            if (vault.loadFor(session.serverBaseUrl)?.token == session.token) vault.save(refreshed)
            refreshed
        } catch (cause: Exception) {
            if (cause is CancellationException) throw cause
            session
        }
    }

    fun hasStoredSession(serverBaseUrl: String): Boolean = vault.loadFor(serverBaseUrl) != null

    suspend fun discoverAuthentication(endpoint: ServerEndpoint): AuthenticationConfiguration =
        LifecycleDiagnostics.timed("auth.discovery") {
            api.validate(endpoint.baseUrl).authentication
        }

    suspend fun startOAuth(endpoint: ServerEndpoint, pkce: PkcePair): PendingOAuth {
        LifecycleDiagnostics.event("oauth.start")
        val started = LifecycleDiagnostics.timed("oauth.start.request") {
            api.startMobileAuth(endpoint.baseUrl, pkce.challenge)
        }
        return PendingOAuth(
            serverBaseUrl = endpoint.baseUrl,
            requestId = started.requestId,
            verifier = pkce.verifier,
            authorizationUrl = started.authorizationUrl,
            expiresAt = started.expiresAt,
        ).also {
            vault.savePendingOAuth(it)
            LifecycleDiagnostics.event("oauth.pending.saved")
        }
    }

    /** Starts a sign-in that a phone approves; nothing is persisted because the TV polls while the code is on screen. */
    suspend fun startTvPairing(endpoint: ServerEndpoint, pkce: PkcePair): TvPairing =
        TvPairing(api.startTvAuth(endpoint.baseUrl, pkce.challenge), pkce.verifier)

    /** Returns null while approval is pending and throws once the request is rejected or expired. */
    suspend fun pollTvPairing(endpoint: ServerEndpoint, pairing: TvPairing): AccountStatus.SignedIn? {
        val exchanged = api.exchangeTvAuth(endpoint.baseUrl, pairing.request.requestId, pairing.verifier) ?: return null
        val session = StoredSession(endpoint.baseUrl, exchanged.token, exchanged.expiresAt)
        vault.save(session)
        LifecycleDiagnostics.event("tv-pairing.session.saved")
        return saveSignedIn(session, api.bootstrap(endpoint.baseUrl, session.token))
    }

    fun hasPendingOAuth(serverBaseUrl: String): Boolean = vault.pendingOAuth(serverBaseUrl) != null

    fun pendingOAuth(serverBaseUrl: String): PendingOAuth? = vault.pendingOAuth(serverBaseUrl)

    suspend fun completeOAuth(endpoint: ServerEndpoint, callbackUrl: String): AccountStatus {
        LifecycleDiagnostics.event("oauth.callback.received")
        val pending = vault.pendingOAuth(endpoint.baseUrl)
            ?: return AccountStatus.Error("This OAuth callback has no matching sign-in request")
        val callback = runCatching { Url(callbackUrl) }.getOrElse {
            vault.clearPendingOAuth()
            return AccountStatus.Error("The OAuth callback was malformed")
        }
        val error = callback.parameters["error"]
        if (error != null) {
            vault.clearPendingOAuth()
            LifecycleDiagnostics.event("oauth.callback.rejected", "reason=provider-error")
            return AccountStatus.Error("OAuth sign-in failed: $error")
        }
        val requestId = callback.parameters["request"]
        val code = callback.parameters["code"]
        if (requestId != pending.requestId || code.isNullOrBlank()) {
            vault.clearPendingOAuth()
            LifecycleDiagnostics.event("oauth.callback.rejected", "reason=unmatched")
            return AccountStatus.Error("The OAuth callback did not match this device")
        }
        return try {
            val exchanged = LifecycleDiagnostics.timed("oauth.exchange") {
                api.exchangeMobileAuth(
                    endpoint.baseUrl,
                    pending.requestId,
                    code,
                    pending.verifier,
                )
            }
            val session = StoredSession(endpoint.baseUrl, exchanged.token, exchanged.expiresAt)
            vault.save(session)
            vault.clearPendingOAuth()
            LifecycleDiagnostics.event("oauth.session.saved")
            saveSignedIn(session, LifecycleDiagnostics.timed("oauth.bootstrap") {
                api.bootstrap(endpoint.baseUrl, session.token)
            })
        } catch (cause: Exception) {
            if (cause is CancellationException) throw cause
            val retryable = keepOAuthPending(cause)
            if (!retryable) vault.clearPendingOAuth()
            LifecycleDiagnostics.event(
                "oauth.callback.failed",
                "retryable=$retryable",
            )
            AccountStatus.Error(cause.message ?: "Unable to complete OAuth sign-in")
        }
    }

    suspend fun restore(endpoint: ServerEndpoint): AccountStatus {
        LifecycleDiagnostics.event("auth.restore.start")
        val authentication = try {
            LifecycleDiagnostics.timed("auth.restore.validate") {
                discoverAuthentication(endpoint)
            }
        } catch (cause: Exception) {
            if (cause is CancellationException) throw cause
            LifecycleDiagnostics.event("auth.restore.failed", "phase=validate")
            return cachedAccount(endpoint.baseUrl) ?: AccountStatus.Error("Unable to reach this server")
        }
        val session = vault.loadFor(endpoint.baseUrl)
        if (session == null) {
            LifecycleDiagnostics.event("auth.restore.signed-out", "session=absent")
            return AccountStatus.SignedOut(authentication)
        }
        return try {
            val bootstrap = LifecycleDiagnostics.timed("auth.restore.bootstrap") {
                api.bootstrap(endpoint.baseUrl, session.token)
            }
            LifecycleDiagnostics.event("auth.restore.signed-in")
            saveSignedIn(session, bootstrap)
        } catch (cause: Exception) {
            if (cause is CancellationException) throw cause
            if ((cause as? ServerRequestException)?.statusCode == 401) {
                vault.clear()
                LifecycleDiagnostics.event("auth.restore.expired", "status=401")
                AccountStatus.SignedOut(authentication, "Your session expired. Sign in again.")
            } else {
                LifecycleDiagnostics.event("auth.restore.failed", "phase=bootstrap")
                cachedAccount(endpoint.baseUrl) ?: AccountStatus.Error("Unable to synchronize your account")
            }
        }
    }

    /** The account as the server has it now, or null when it did not change or cannot be loaded. */
    suspend fun refresh(current: AccountStatus.SignedIn): AccountStatus.SignedIn? = try {
        val bootstrap = api.bootstrap(current.session.serverBaseUrl, current.session.token)
        if (bootstrap == current.bootstrap) {
            null
        } else {
            vault.saveBootstrap(current.session, bootstrap)
            current.copy(bootstrap = bootstrap, cached = false)
        }
    } catch (cause: Exception) {
        if (cause is CancellationException) throw cause
        null
    }

    suspend fun signIn(
        endpoint: ServerEndpoint,
        authentication: AuthenticationConfiguration,
        email: String,
        password: String,
    ): AccountStatus = try {
        LifecycleDiagnostics.event("auth.sign-in.start")
        val authenticated = api.signIn(endpoint.baseUrl, email, password)
        val session = StoredSession(endpoint.baseUrl, authenticated.token)
        val bootstrap = api.bootstrap(endpoint.baseUrl, session.token)
        vault.save(session)
        LifecycleDiagnostics.event("auth.sign-in.succeeded")
        saveSignedIn(session, bootstrap)
    } catch (cause: Exception) {
        if (cause is CancellationException) throw cause
        LifecycleDiagnostics.event("auth.sign-in.failed")
        AccountStatus.SignedOut(
            authentication,
            cause.message ?: "Unable to sign in",
        )
    }

    suspend fun register(
        endpoint: ServerEndpoint,
        authentication: AuthenticationConfiguration,
        email: String,
        password: String,
    ): AccountStatus = try {
        LifecycleDiagnostics.event("auth.register.start")
        val authenticated = api.register(endpoint.baseUrl, email, password)
        val session = StoredSession(endpoint.baseUrl, authenticated.token)
        val bootstrap = api.bootstrap(endpoint.baseUrl, session.token)
        vault.save(session)
        LifecycleDiagnostics.event("auth.register.succeeded")
        val signedIn = saveSignedIn(session, bootstrap)
        runCatching { api.generateRecoveryCodes(endpoint.baseUrl, session.token) }
            .getOrNull()
            ?.let { AccountStatus.RecoveryCodes(it, signedIn) }
            ?: signedIn
    } catch (cause: Exception) {
        if (cause is CancellationException) throw cause
        LifecycleDiagnostics.event("auth.register.failed")
        AccountStatus.SignedOut(
            authentication,
            cause.message ?: "Unable to create the account",
        )
    }

    private fun keepOAuthPending(cause: Throwable): Boolean {
        val status = (cause as? ServerRequestException)?.statusCode
        return status == null || status == 408 || status == 425 || status == 429 || status >= 500
    }

    suspend fun recover(endpoint: ServerEndpoint, authentication: AuthenticationConfiguration, email: String, code: String, password: String): AccountStatus = try {
        api.recoverAccount(endpoint.baseUrl, email, code, password)
        AccountStatus.SignedOut(authentication, "Password reset. You can sign in now.")
    } catch (cause: Exception) {
        if (cause is CancellationException) throw cause
        AccountStatus.SignedOut(authentication, "Recovery failed")
    }

    suspend fun signOut(endpoint: ServerEndpoint, session: StoredSession): AccountStatus {
        vault.clear()
        try {
            api.signOut(endpoint.baseUrl, session.token)
        } catch (cause: Exception) {
            if (cause is CancellationException) throw cause
        }
        val authentication = try {
            discoverAuthentication(endpoint)
        } catch (cause: Exception) {
            if (cause is CancellationException) throw cause
            AuthenticationConfiguration(false, false, OidcConfiguration(false))
        }
        return AccountStatus.SignedOut(authentication)
    }

    suspend fun createHousehold(
        endpoint: ServerEndpoint,
        signedIn: AccountStatus.SignedIn,
        householdName: String,
        profileName: String,
    ): AccountStatus = try {
        api.createHousehold(
            endpoint.baseUrl,
            signedIn.session.token,
            householdName,
            profileName,
        )
        saveSignedIn(signedIn.session, api.bootstrap(endpoint.baseUrl, signedIn.session.token))
    } catch (cause: Exception) {
        if (cause is CancellationException) throw cause
        AccountStatus.Error("Unable to create your household")
    }
}
