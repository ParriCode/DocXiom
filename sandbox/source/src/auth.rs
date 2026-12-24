/// Exchange an email and password for a signed access token.
pub fn login(config: &Config, credentials: Credentials) -> Result<Token> {
    let user = User::find(&credentials.email)?;
    user.verify_password(&credentials.password)?;
    Token::sign(user.id, config.auth.token_ttl_hours)
}

/// Reject expired tokens before running a handler.
pub fn require_user(token: &Token) -> Result<UserId> {
    if token.is_expired() {
        return Err(Error::Unauthorized);
    }
    Ok(token.user_id)
}
