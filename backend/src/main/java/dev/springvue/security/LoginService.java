package dev.springvue.security;

import dev.springvue.entity.User;
import dev.springvue.repository.UserRepository;
import org.springframework.security.crypto.password.PasswordEncoder;
import org.springframework.stereotype.Service;

import java.nio.charset.StandardCharsets;
import java.util.Optional;
import java.util.UUID;

@Service
public class LoginService {

    /** bcrypt only reads the first 72 bytes; longer passwords are refused, not truncated. */
    public static final int MAX_PASSWORD_BYTES = 72;

    private final UserRepository users;
    private final PasswordEncoder encoder;
    private final String dummyHash;

    public LoginService(UserRepository users, PasswordEncoder encoder) {
        this.users = users;
        this.encoder = encoder;
        // Made by the same encoder, so checking it costs the same as checking a real hash.
        this.dummyHash = encoder.encode(UUID.randomUUID().toString());
    }

    public static boolean passwordTooLong(String password) {
        return password.getBytes(StandardCharsets.UTF_8).length > MAX_PASSWORD_BYTES;
    }

    /**
     * Returns the user if the password matches. Runs bcrypt whether or not the user exists,
     * so response time doesn't reveal which usernames are real (S1).
     */
    public Optional<User> authenticate(String username, String password) {
        Optional<User> user = users.findByUsername(username);
        String hash = user.map(User::getPasswordHash).orElse(dummyHash);
        boolean matches = encoder.matches(password, hash);
        return matches ? user : Optional.empty();
    }
}
