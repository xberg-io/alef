package com.test;

class InvalidInputException extends TestLibRsException {
    InvalidInputException(String message) { super(0, message); }
}

class ConversionErrorException extends TestLibRsException {
    ConversionErrorException(String message) { super(1, message); }
}

class CoreErrorException extends TestLibRsException {
    CoreErrorException(String message) { super(2, message); }
}

class PanicException extends TestLibRsException {
    PanicException(String message) { super(3, message); }
}

class OperationCancelledException extends TestLibRsException {
    OperationCancelledException(String message) { super(5, message); }
}

class NativeArgumentException extends TestLibRsException {
    NativeArgumentException(String message) { super(6, message); }
}

class NativeJsonException extends TestLibRsException {
    NativeJsonException(String message) { super(7, message); }
}

class RejectedException extends TestLibRsException {
    RejectedException(String message) { super(1000, message); }
}
