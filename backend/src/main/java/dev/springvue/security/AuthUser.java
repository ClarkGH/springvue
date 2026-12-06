package dev.springvue.security;

/** The logged-in user, resolved once per request by {@link JwtAuthFilter}. */
public record AuthUser(Long id, String username) {
}
