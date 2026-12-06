package dev.springvue.security;

import dev.springvue.entity.User;
import dev.springvue.repository.UserRepository;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.springframework.security.crypto.bcrypt.BCryptPasswordEncoder;

import java.util.Optional;

import static org.assertj.core.api.Assertions.assertThat;
import static org.mockito.ArgumentMatchers.anyString;
import static org.mockito.ArgumentMatchers.eq;
import static org.mockito.Mockito.clearInvocations;
import static org.mockito.Mockito.mock;
import static org.mockito.Mockito.spy;
import static org.mockito.Mockito.times;
import static org.mockito.Mockito.verify;
import static org.mockito.Mockito.when;

class LoginServiceTest {

    // Cost 4 keeps the test fast; the app uses 10.
    private final BCryptPasswordEncoder encoder = spy(new BCryptPasswordEncoder(4));
    private final UserRepository users = mock(UserRepository.class);
    private LoginService service;
    private User alice;

    @BeforeEach
    void setUp() {
        alice = new User();
        alice.setUsername("alice");
        alice.setPasswordHash(encoder.encode("right"));
        when(users.findByUsername("alice")).thenReturn(Optional.of(alice));
        when(users.findByUsername("nobody")).thenReturn(Optional.empty());
        service = new LoginService(users, encoder);
        clearInvocations(encoder);
    }

    @Test
    void unknownUserStillRunsBcrypt() {
        assertThat(service.authenticate("nobody", "anything")).isEmpty();
        verify(encoder, times(1)).matches(eq("anything"), anyString());
    }

    @Test
    void wrongPasswordIsRejected() {
        assertThat(service.authenticate("alice", "wrong")).isEmpty();
        verify(encoder, times(1)).matches("wrong", alice.getPasswordHash());
    }

    @Test
    void rightPasswordReturnsTheUser() {
        assertThat(service.authenticate("alice", "right")).contains(alice);
    }

    @Test
    void passwordLengthIsCountedInBytes() {
        assertThat(LoginService.passwordTooLong("a".repeat(72))).isFalse();
        assertThat(LoginService.passwordTooLong("a".repeat(73))).isTrue();
        // 36 characters, 72 bytes; then 37 characters, 74 bytes.
        assertThat(LoginService.passwordTooLong("é".repeat(36))).isFalse();
        assertThat(LoginService.passwordTooLong("é".repeat(37))).isTrue();
    }
}
