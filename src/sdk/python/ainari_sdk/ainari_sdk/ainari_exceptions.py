# SPDX-FileCopyrightText: 2024 Tobias Anker <tobias.anker@kitsunemimi.moe>
# SPDX-License-Identifier: Apache-2.0


class NotFoundException(Exception):
    def __init__(self, message):
        self.message = message
        super().__init__(message)


class UnauthorizedException(Exception):
    def __init__(self, message):
        self.message = message
        super().__init__(message)


class ForbiddenException(Exception):
    def __init__(self, message):
        self.message = message
        super().__init__(message)


class BadRequestException(Exception):
    def __init__(self, message):
        self.message = message
        super().__init__(message)


class ConflictException(Exception):
    def __init__(self, message):
        self.message = message
        super().__init__(message)


class LockedException(ConflictException):
    """
    The project is locked by a running backup or restore, or by an admin, so it can only be read.
    It is a conflict as well, so it is also caught as ConflictException.
    """


class InternalServerErrorException(Exception):
    def __init__(self):
        super().__init__("Server internal error appeared.")
