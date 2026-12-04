// The vector checks on an Android device or emulator, against the library in jniLibs and the
// vector files packed as the test APK's assets.

package xyz.outcome.hip4

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class VectorsDeviceTest {
    // The test APK's own assets (`context`, not `targetContext`).
    private val read: (String) -> String = { name ->
        InstrumentationRegistry.getInstrumentation().context.assets.open(name).bufferedReader().use { it.readText() }
    }

    @Test fun allVectors() = assertEquals(VectorChecks.TOTAL, VectorChecks.runAll(read))

    @Test fun badKeyLengthsThrow() = VectorChecks.badKeyLengthsThrow()

    @Test fun keyBufferWithOffsetSignsLikeFreshBuffer() = VectorChecks.keyBufferWithOffsetSignsLikeFreshBuffer(read)

    @Test fun heapBufferIsRefused() = VectorChecks.heapBufferIsRefused(read)

    @Test fun oversizedActionJsonThrowsInputTooLarge() = VectorChecks.oversizedActionJsonThrowsInputTooLarge(read)

    @Test fun unsupportedActionTypeThrows() = VectorChecks.unsupportedActionTypeThrows(read)

    @Test fun cryptoProviderVectors() = VectorChecks.cryptoProviderVectors()
}
