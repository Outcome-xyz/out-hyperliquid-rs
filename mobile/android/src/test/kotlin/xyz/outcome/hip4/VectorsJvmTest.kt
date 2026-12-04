// The vector checks on the JVM, against the host library (target/debug, through
// jna.library.path) and the vector files the collectVectors task gathers (vectors.dir).

package xyz.outcome.hip4

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Test

class VectorsJvmTest {
    private val read: (String) -> String = { name ->
        val dir = System.getProperty("vectors.dir") ?: error("vectors.dir is not set: run through Gradle")
        File(dir, name).readText()
    }

    @Test fun allVectors() = assertEquals(VectorChecks.TOTAL, VectorChecks.runAll(read))

    @Test fun badKeyLengthsThrow() = VectorChecks.badKeyLengthsThrow()

    @Test fun keyBufferWithOffsetSignsLikeFreshBuffer() = VectorChecks.keyBufferWithOffsetSignsLikeFreshBuffer(read)

    @Test fun heapBufferIsRefused() = VectorChecks.heapBufferIsRefused(read)

    @Test fun oversizedActionJsonThrowsInputTooLarge() = VectorChecks.oversizedActionJsonThrowsInputTooLarge(read)

    @Test fun unsupportedActionTypeThrows() = VectorChecks.unsupportedActionTypeThrows(read)

    @Test fun cryptoProviderVectors() = VectorChecks.cryptoProviderVectors()
}
