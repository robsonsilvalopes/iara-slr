@extends('layouts/blankLayout')

@section('title', 'Connect the desktop app')

@section('page-style')
@vite(['resources/assets/vendor/scss/pages/page-auth.scss'])
@endsection

@section('content')
<div class="position-relative">
    <div class="authentication-wrapper authentication-basic container-p-y">
        <div class="authentication-inner py-6 mx-4">
            <div class="card p-sm-7 p-2">
                <div class="app-brand justify-content-center mt-5">
                    <a href="{{ url('/') }}" class="app-brand-link gap-3">
                        <span class="app-brand-logo demo">@include('_partials.macros')</span>
                        <span class="app-brand-text demo text-heading fw-semibold">{{ config('variables.templateName') }}</span>
                    </a>
                </div>

                <div class="card-body mt-1">
                    <h4 class="mb-1">Connect {{ $client->name }}</h4>
                    <p class="mb-4">
                        The desktop app on this computer asks to sync with your account,
                        <strong>{{ $user->email }}</strong>.
                    </p>

                    @if (count($scopes) > 0)
                        <p class="mb-2">It will be able to:</p>
                        <ul class="mb-5">
                            @foreach ($scopes as $scope)
                                <li>{{ $scope->description }}</li>
                            @endforeach
                        </ul>
                    @endif

                    <p class="text-muted small mb-5">
                        You can disconnect it at any time in Settings, under Connected desktops.
                        If you did not start this from the desktop app, deny.
                    </p>

                    <div class="d-flex gap-3">
                        <form method="post" action="{{ route('passport.authorizations.approve') }}" class="flex-grow-1">
                            @csrf
                            <input type="hidden" name="state" value="{{ $request->state }}">
                            <input type="hidden" name="client_id" value="{{ $client->getKey() }}">
                            <input type="hidden" name="auth_token" value="{{ $authToken }}">
                            <button type="submit" class="btn btn-primary w-100">Allow</button>
                        </form>

                        <form method="post" action="{{ route('passport.authorizations.deny') }}" class="flex-grow-1">
                            @csrf
                            @method('DELETE')
                            <input type="hidden" name="state" value="{{ $request->state }}">
                            <input type="hidden" name="client_id" value="{{ $client->getKey() }}">
                            <input type="hidden" name="auth_token" value="{{ $authToken }}">
                            <button class="btn btn-outline-secondary w-100">Deny</button>
                        </form>
                    </div>
                </div>
            </div>
        </div>
    </div>
</div>
@endsection
