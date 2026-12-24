package media.conduit.mobile.downloads

import platform.Foundation.NSURLSessionConfiguration

internal actual fun transferSession(id: String): NSURLSessionConfiguration =
    NSURLSessionConfiguration.backgroundSessionConfigurationWithIdentifier(id)
