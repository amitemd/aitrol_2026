<svg class="amb-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    @switch($icono)
        @case('tooth')
            <path d="M12 4.5c-1.5 0-2.2-1-4-1C5.5 3.5 4 5.5 4 8c0 2.8 1.5 4.3 2 7 .5 2.6 1.2 5.5 2.7 5.5 1.6 0 1.4-5.5 3.3-5.5s1.7 5.5 3.3 5.5c1.5 0 2.2-2.9 2.7-5.5.5-2.7 2-4.2 2-7 0-2.5-1.5-4.5-4-4.5-1.8 0-2.5 1-4 1Z"/>
            @break
        @case('calendar')
            <rect x="3" y="5" width="18" height="16" rx="2"/><path d="M7 3v4m10-4v4M3 10h18m-13 5h3m3 0h2"/>
            @break
        @case('grid')
            <rect x="4" y="4" width="16" height="16" rx="2"/><path d="M4 9h16M9 9v11m6-11v11"/>
            @break
        @case('bed')
            <path d="M3 18v-9m0 6h18m0 3v-6a2 2 0 0 0-2-2h-7v5"/><rect x="5" y="10" width="5" height="3" rx="1"/>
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
        @case('eye')
            <path d="M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6-10-6-10-6Z"/><circle cx="12" cy="12" r="2.5"/>
            @break
        @case('chevron-down')
            <path d="m6 9 6 6 6-6"/>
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
        @case('search')
            <circle cx="10.5" cy="10.5" r="6"/><path d="m15 15 5 5"/>
            @break
        @case('arrow-left')
            <path d="M20 12H4m7-7-7 7 7 7"/>
            @break
        @case('arrow-right')
            <path d="M4 12h16m-7-7 7 7-7 7"/>
            @break
        @case('save')
            <path d="M5 3h12l4 4v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Zm2 0v6h10V3M7 21v-8h10v8"/>
            @break
        @case('plus')
            <path d="M12 5v14M5 12h14"/>
            @break
        @case('trash')
            <path d="M4 7h16M10 11v6m4-6v6M9 7V4h6v3m3 0-1 13H7L6 7"/>
            @break
        @case('play')
            <path d="m8 5 12 7-12 7V5Z"/>
            @break
        @case('login')
            <path d="M12 4h7a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1h-7M3 12h12m-4-4 4 4-4 4"/>
            @break
        @case('x-circle')
            <circle cx="12" cy="12" r="9"/><path d="m9 9 6 6m0-6-6 6"/>
            @break
        @case('download')
            <path d="M12 3v12m-4-4 4 4 4-4M4 16v4h16v-4"/>
            @break
        @case('printer')
            <path d="M7 8V3h10v5M7 17H4a1 1 0 0 1-1-1v-6a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v6a1 1 0 0 1-1 1h-3M7 14h10v7H7Zm10-3h1"/>
            @break
        @case('adjust')
            <path d="M4 7h2m4 0h10M4 17h10m4 0h2"/><circle cx="8" cy="7" r="2"/><circle cx="16" cy="17" r="2"/>
            @break
        @case('contact')
            <rect x="3" y="5" width="18" height="14" rx="2"/><circle cx="9" cy="10" r="2"/><path d="M6 16a3 3 0 0 1 6 0m3-6h3m-3 4h3"/>
            @break
        @case('clipboard2-plus')
            <path d="M9 5H7a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-2M12 10v7m-3.5-3.5h7"/><rect x="9" y="3" width="6" height="4" rx="1"/>
            @break
        @default
            <path d="M7 3h7l5 5v12a1 1 0 0 1-1 1H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Zm7 0v6h5M9 13h6m-6 4h6"/>
    @endswitch
</svg>
