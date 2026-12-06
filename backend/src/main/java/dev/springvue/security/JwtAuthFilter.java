package dev.springvue.security;

import dev.springvue.repository.UserRepository;
import io.jsonwebtoken.JwtException;
import jakarta.servlet.FilterChain;
import jakarta.servlet.ServletException;
import jakarta.servlet.http.HttpServletRequest;
import jakarta.servlet.http.HttpServletResponse;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.security.authentication.UsernamePasswordAuthenticationToken;
import org.springframework.security.core.context.SecurityContextHolder;
import org.springframework.security.web.authentication.WebAuthenticationDetailsSource;
import org.springframework.web.filter.OncePerRequestFilter;

import java.io.IOException;
import java.util.Collections;

/**
 * Not a {@code @Component}: Spring Boot would also register it as a servlet filter on every path.
 * {@link dev.springvue.config.SecurityConfig} adds it to the /api chain only.
 */
public class JwtAuthFilter extends OncePerRequestFilter {

    private static final Logger log = LoggerFactory.getLogger(JwtAuthFilter.class);
    private static final String PREFIX = "Bearer ";

    private final JwtService jwtService;
    private final UserRepository users;

    public JwtAuthFilter(JwtService jwtService, UserRepository users) {
        this.jwtService = jwtService;
        this.users = users;
    }

    @Override
    protected void doFilterInternal(HttpServletRequest request, HttpServletResponse response,
                                    FilterChain filterChain) throws ServletException, IOException {
        String header = request.getHeader("Authorization");
        if (header != null && header.startsWith(PREFIX)) {
            authenticate(header.substring(PREFIX.length()), request);
        }
        // Left unauthenticated, the request gets 401 from the entry point.
        filterChain.doFilter(request, response);
    }

    private void authenticate(String token, HttpServletRequest request) {
        String username;
        try {
            username = jwtService.getUsernameFromToken(token);
        } catch (JwtException | IllegalArgumentException e) {
            // Never log the token: it's a working credential until it expires.
            log.debug("Rejected bearer token: {}", e.getClass().getSimpleName());
            return;
        }
        users.findByUsername(username).ifPresentOrElse(user -> {
            AuthUser principal = new AuthUser(user.getId(), user.getUsername());
            UsernamePasswordAuthenticationToken auth =
                    new UsernamePasswordAuthenticationToken(principal, null, Collections.emptyList());
            auth.setDetails(new WebAuthenticationDetailsSource().buildDetails(request));
            SecurityContextHolder.getContext().setAuthentication(auth);
        }, () -> log.debug("Rejected bearer token: user no longer exists"));
    }
}
