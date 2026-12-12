{{-- Settings → Connected desktops: installations of the desktop app synced with this account --}}
<div class="card mb-6" id="connected-desktops">
    <div class="card-header">
        <h5 class="card-title mb-0">Connected desktops</h5>
    </div>
    <div class="card-body">
        @if (session('success'))
            <div class="alert alert-success">{{ session('success') }}</div>
        @endif

        @if ($devices->isEmpty())
            <p class="mb-0 text-muted">No desktop app is connected to your account.</p>
        @else
            <p class="text-muted">Disconnecting a desktop signs it out: it needs to sign in again to sync.</p>
            <div class="table-responsive">
                <table class="table">
                    <thead>
                        <tr>
                            <th>Installation</th>
                            <th>Last sync</th>
                            <th>Address</th>
                            <th></th>
                        </tr>
                    </thead>
                    <tbody>
                        @foreach ($devices as $device)
                            <tr>
                                <td>
                                    <div>{{ $device->user_agent ?: 'AI LitReview Desktop' }}</div>
                                    <small class="text-muted">{{ $device->client_id }}</small>
                                </td>
                                <td>{{ $device->last_seen_at ? \Illuminate\Support\Carbon::parse($device->last_seen_at)->diffForHumans() : '—' }}</td>
                                <td>{{ $device->ip ?: '—' }}</td>
                                <td class="text-end">
                                    <form method="post" action="{{ route('settings.devices.destroy', $device->id) }}"
                                          onsubmit="return confirm('Disconnect this desktop?');">
                                        @csrf
                                        @method('DELETE')
                                        <button class="btn btn-sm btn-outline-danger">Disconnect</button>
                                    </form>
                                </td>
                            </tr>
                        @endforeach
                    </tbody>
                </table>
            </div>
        @endif
    </div>
</div>
