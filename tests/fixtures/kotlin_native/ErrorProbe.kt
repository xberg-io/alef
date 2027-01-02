package sample

fun describe(error: ShapeError): String = when (error) {
    is ShapeError.Closed -> "closed"
    is ShapeError.Denied -> "denied"
    is ShapeError.Other -> "other"
    is ShapeError.Pair -> "pair"
    is ShapeError.Http -> "http ${error.statusCodeValue} ${error.messageValue.orEmpty()} ${error.statusCode}"
    is ShapeError.Wrapped -> "wrapped ${error.causeValue} ${error.attempts}"
}

fun thrown(): String? = try {
    SampleCore.shape(1)
    SampleCore.plain()
    null
} catch (error: ShapeError) {
    "${error.message} ${error.isTransient} ${error.errorType} ${error.retryAfter} ${describe(error)}"
} catch (error: PlainError) {
    error.message
}
