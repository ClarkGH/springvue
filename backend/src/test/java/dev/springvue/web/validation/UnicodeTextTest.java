package dev.springvue.web.validation;

import org.junit.jupiter.api.Test;

import static org.assertj.core.api.Assertions.assertThat;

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
    void countsCodePointsNotUtf16Units() {
        assertThat(UnicodeText.codePoints("😀😀")).isEqualTo(2);
    }
}
