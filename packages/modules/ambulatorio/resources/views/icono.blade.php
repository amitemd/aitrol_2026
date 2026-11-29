<svg class="amb-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    @switch($icono)
        @case('calendar')
            <rect x="3" y="5" width="18" height="16" rx="2"/><path d="M7 3v4m10-4v4M3 10h18m-13 5h3m3 0h2"/>
            @break
        @case('grid')
            <rect x="4" y="4" width="16" height="16" rx="2"/><path d="M4 9h16M9 9v11m6-11v11"/>
            @break
        @case('droplet')
            <path d="M10 3h4m-3 0v7L5 18a2 2 0 0 0 2 3h10a2 2 0 0 0 2-3l-6-8V3M8 15h8"/>
            @break
        @case('activity')
        @case('clipboard2-pulse')
            <path d="M3 12h4l3-7 4 14 3-7h4"/>
            @break
        @case('capsule')
            <path d="M19 5a5 5 0 0 1 0 7l-7 7a5 5 0 0 1-7-7l7-7a5 5 0 0 1 7 0ZM9 9l6 6"/>
            @break
        @case('image')
            <rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="9" cy="9" r="1.5"/><path d="m4 17 4-4 3 3 4-5 5 6"/>
            @break
        @case('shield-plus')
        @case('file-earmark-medical')
            <path d="M12 22c4-2 7-5 7-9V5l-7-3-7 3v8c0 4 3 7 7 9Z"/><path d="M12 8v7m-3.5-3.5h7"/>
            @break
        @case('users')
            <circle cx="10" cy="8" r="3"/><path d="M3 20v-2a4 4 0 0 1 4-4h6a4 4 0 0 1 4 4v2M17 5a3 3 0 0 1 0 6m2 3a3 3 0 0 1 3 3v3"/>
            @break
        @case('check')
            <circle cx="12" cy="12" r="9"/><path d="m8 12 3 3 5-6"/>
            @break
        @case('clock')
            <circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>
            @break
        @default
            <path d="M7 3h7l5 5v12a1 1 0 0 1-1 1H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Zm7 0v6h5M9 13h6m-6 4h6"/>
    @endswitch
</svg>
