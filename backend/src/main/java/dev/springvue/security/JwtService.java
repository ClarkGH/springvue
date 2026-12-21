package dev.springvue.security;

import dev.springvue.config.JwtProperties;
import io.jsonwebtoken.Claims;
import io.jsonwebtoken.Jws;
import io.jsonwebtoken.JwtException;
import io.jsonwebtoken.Jwts;
import io.jsonwebtoken.UnsupportedJwtException;
import io.jsonwebtoken.security.Keys;
import org.springframework.core.env.Environment;
import org.springframework.core.env.Profiles;
import org.springframework.stereotype.Service;

import javax.crypto.SecretKey;
import java.nio.charset.StandardCharsets;
import java.util.Date;
import java.util.Set;

@Service
public class JwtService {

    public static final String ISSUER = "springvue";
    public static final String AUDIENCE = "springvue-api";
    static final String ALGORITHM = "HS512";

    /** Secrets published on GitHub (application-dev.yml and application-local.yml.example). */
    static final Set<String> PUBLISHED_SECRETS = Set.of(
            "springvue-dev-secret-min-256-bits-for-hs256-please-override-in-prod",
            "your-min-32-byte-secret-for-hs256-at-least-256-bits-recommended");

    private final JwtProperties properties;
    private final SecretKey key;

    public JwtService(JwtProperties properties, Environment environment) {
        requireUsableSecret(properties.secret(), environment.acceptsProfiles(Profiles.of("dev")));
        this.properties = properties;
        this.key = Keys.hmacShaKeyFor(properties.secret().getBytes(StandardCharsets.UTF_8));
    }

    static void requireUsableSecret(String secret, boolean devProfile) {
        if (!devProfile && PUBLISHED_SECRETS.contains(secret)) {
            throw new IllegalStateException(
                    "app.jwt.secret is a published example secret, which is only allowed with the dev profile. "
                            + "Set APP_JWT_SECRET to a new value (openssl rand -base64 64).");
        }
    }

    public String generateToken(String username) {
        long now = System.currentTimeMillis();
        return Jwts.builder()
                .issuer(ISSUER)
                .audience().add(AUDIENCE).and()
                .subject(username)
                .issuedAt(new Date(now))
                .expiration(new Date(now + properties.expirationMs()))
                .signWith(key, Jwts.SIG.HS512)
                .compact();
    }

    /**
     * Returns the token's username, or throws {@link JwtException} if the token is
     * unsigned, tampered with, expired, or not one this service issued.
     */
    public String getUsernameFromToken(String token) {
        Jws<Claims> jws = Jwts.parser()
                .verifyWith(key)
                .requireIssuer(ISSUER)
                .requireAudience(AUDIENCE)
                .build()
                .parseSignedClaims(token);
        // jjwt verifies with whatever HMAC algorithm the header names, and a 64-byte key fits all three.
        if (!ALGORITHM.equals(jws.getHeader().getAlgorithm())) {
            throw new UnsupportedJwtException("Unexpected algorithm " + jws.getHeader().getAlgorithm());
        }
        // jjwt only checks exp when it's present; without this, a token missing it never expires.
        if (jws.getPayload().getExpiration() == null) {
            throw new UnsupportedJwtException("Token has no expiration");
        }
        String subject = jws.getPayload().getSubject();
        if (subject == null || subject.isBlank()) {
            throw new UnsupportedJwtException("Token has no subject");
        }
        return subject;
    }
}
