package media.conduit.mobile

import android.os.Build

/** Android 11 and older can't blur. Android 12 can, but the glass keeps showing what was behind it when first drawn. */
internal actual val frostedGlassSupported: Boolean = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
