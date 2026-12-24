package media.conduit.mobile.downloads

import platform.Foundation.NSURLSessionConfiguration

/** The simulator's transfer service refused connections in CI, so here transfers only run while the app does. */
internal actual fun transferSession(id: String): NSURLSessionConfiguration =
    NSURLSessionConfiguration.defaultSessionConfiguration
