package dev.springvue.web.validation;

import org.junit.jupiter.api.Test;

import java.time.Duration;

import static org.assertj.core.api.Assertions.assertThat;
import static org.junit.jupiter.api.Assertions.assertTimeoutPreemptively;

class UnicodeTextTest {

    @Test
    void trimsEveryUnicodeSpaceAtTheEdges() {
        assertThat(UnicodeText.trim("\u00A0\u2003 \t milk \n\u3000")).isEqualTo("milk");
    }

    @Test
    void keepsSpacesInTheMiddle() {
        assertThat(UnicodeText.trim(" oat\u00A0milk ")).isEqualTo("oat\u00A0milk");
    }

    @Test
    void zeroWidthSpaceIsNotWhitespace() {
        // Not in Unicode's White_Space set, so Rust's trim() keeps it too.
        assertThat(UnicodeText.trim("\u200Bx")).isEqualTo("\u200Bx");
    }

    @Test
    void allWhitespaceTrimsToEmpty() {
        assertThat(UnicodeText.trim(" \t\n ")).isEmpty();
        assertThat(UnicodeText.trim("")).isEmpty();
    }

    @Test
    void emojiAtTheEdgesAreKept() {
        assertThat(UnicodeText.trim(" 😀 ")).isEqualTo("😀");
    }

    @Test
    void longInnerRunOfSpacesTrimsQuickly() {
        // The old regex took ~0.8 s on this; linear trimming takes well under a millisecond.
        String title = "x" + " ".repeat(16_000) + "x";
        assertTimeoutPreemptively(Duration.ofMillis(200), () -> assertThat(UnicodeText.trim(title)).isEqualTo(title));
    }

    @Test
    void countsCodePointsNotUtf16Units() {
        assertThat(UnicodeText.codePoints("😀😀")).isEqualTo(2);
    }
}
