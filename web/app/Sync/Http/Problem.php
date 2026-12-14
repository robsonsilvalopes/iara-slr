<?php

namespace App\Sync\Http;

use Illuminate\Auth\Access\AuthorizationException;
use Illuminate\Auth\AuthenticationException;
use Illuminate\Database\Eloquent\ModelNotFoundException;
use Illuminate\Http\Exceptions\PostTooLargeException;
use Illuminate\Http\Exceptions\ThrottleRequestsException;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;
use Illuminate\Validation\ValidationException;
use Laravel\Passport\Exceptions\AuthenticationException as PassportAuthenticationException;
use Laravel\Passport\Exceptions\MissingScopeException;
use RuntimeException;
use Symfony\Component\HttpKernel\Exception\HttpExceptionInterface;
use Throwable;

/**
 * An error of the sync API in the RFC 9457 format (application/problem+json), with the stable
 * `code` of the contract (schemas/api.json → problem).
 */
class Problem extends RuntimeException
{
    private const TITLES = [
        'unauthorized' => 'Sign in again',
        'forbidden' => 'Not allowed',
        'notFound' => 'Not found',
        'invalidRequest' => 'Invalid request',
        'incompatibleVersion' => 'Update the app',
        'cursorExpired' => 'Download the project again',
        'batchTooLarge' => 'Batch too large',
        'batchIdReused' => 'Batch id reused with other changes',
        'projectExists' => 'The project already exists',
        'reviewerClaimed' => 'The reviewer belongs to another account',
        'uploadExpired' => 'The upload expired',
        'uploadOffset' => 'The chunk does not continue the upload',
        'hashMismatch' => 'The file does not match its hash',
        'fileTooLarge' => 'File too large',
        'rateLimited' => 'Too many requests',
        'serverError' => 'Server error',
    ];

    /**
     * @param array<string, mixed> $extra members added to the body (schemaVersions, received)
     * @param array<string, string> $headers
     */
    public function __construct(
        public readonly int $status,
        public readonly string $problemCode,
        ?string $detail = null,
        public readonly array $extra = [],
        public readonly array $headers = [],
    ) {
        parent::__construct($detail ?? self::TITLES[$problemCode] ?? $problemCode);
    }

    public function toResponse(): JsonResponse
    {
        $body = [
            'type' => 'https://sync-api.alr.invalid/v1/problems/' . $this->problemCode,
            'title' => self::TITLES[$this->problemCode] ?? $this->problemCode,
            'status' => $this->status,
            'code' => $this->problemCode,
        ];
        if ($this->getMessage() !== $body['title']) {
            $body['detail'] = $this->getMessage();
        }

        return new JsonResponse($body + $this->extra, $this->status, ['Content-Type' => 'application/problem+json'] + $this->headers);
    }

    public static function isSyncRequest(Request $request): bool
    {
        return $request->is('api/sync/*');
    }

    /** Laravel renders a thrown Problem with this. */
    public function render(Request $request): JsonResponse
    {
        return $this->toResponse();
    }

    /** Renders any exception of a sync request as a problem; null for other requests. */
    public static function renderException(Throwable $e, Request $request): ?JsonResponse
    {
        if (!self::isSyncRequest($request)) {
            return null;
        }

        return self::from($e)->toResponse();
    }

    public static function from(Throwable $e): self
    {
        return match (true) {
            $e instanceof self => $e,
            $e instanceof AuthenticationException, $e instanceof PassportAuthenticationException => new self(401, 'unauthorized'),
            $e instanceof MissingScopeException => new self(403, 'forbidden', 'The token lacks the sync scope.'),
            $e instanceof AuthorizationException => new self(403, 'forbidden'),
            $e instanceof ValidationException => new self(422, 'invalidRequest', implode(' ', $e->validator->errors()->all())),
            $e instanceof ModelNotFoundException => new self(404, 'notFound'),
            $e instanceof ThrottleRequestsException => new self(429, 'rateLimited', null, [], array_intersect_key($e->getHeaders(), ['Retry-After' => 1])),
            $e instanceof PostTooLargeException => new self(413, 'batchTooLarge'),
            $e instanceof HttpExceptionInterface => self::fromStatus($e->getStatusCode(), $e->getMessage()),
            default => self::serverError($e),
        };
    }

    private static function fromStatus(int $status, string $message): self
    {
        $code = match ($status) {
            401 => 'unauthorized',
            403 => 'forbidden',
            404, 405 => 'notFound',
            413 => 'batchTooLarge',
            429 => 'rateLimited',
            default => $status >= 500 ? 'serverError' : 'invalidRequest',
        };

        return new self($status === 405 ? 404 : $status, $code, $message !== '' ? $message : null);
    }

    private static function serverError(Throwable $e): self
    {
        report($e);

        return new self(500, 'serverError', config('app.debug') ? $e->getMessage() : null);
    }
}
