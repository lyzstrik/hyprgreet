-- Minimal dedicated Hyprland Lua config used by greetd for hyprgreet --greeter.
-- Matches laptop panel mode/scale and disables all logos/splashes/wallpapers.

hl.monitor({
    output   = "eDP-1",
    mode     = "preferred",
    position = "0x0",
    scale    = 1.33,
})

hl.monitor({
    output   = "",
    mode     = "preferred",
    position = "auto",
    scale    = 1,
})

local kb_layout = "us,fr"
local f = io.open("/var/cache/hyprgreet/kb-layouts", "r")
if f then
    local line = f:read("*l")
    f:close()
    if line and line ~= "" then
        kb_layout = line
    end
end

hl.config({
    ecosystem = {
        no_donation_nag = true,
        no_update_news  = true,
    },
    misc = {
        force_default_wallpaper    = 0,
        disable_hyprland_logo      = true,
        disable_splash_rendering   = true,
        disable_watchdog_warning   = true,
        disable_scale_notification = true,
        background_color           = 0x1e1f22,
    },
    animations = {
        enabled = false,
    },
    decoration = {
        blur = {
            enabled = false,
        },
        shadow = {
            enabled = false,
        },
    },
    input = {
        kb_layout          = kb_layout,
        kb_options         = "grp:alt_shift_toggle",
        numlock_by_default = true,
    },
})

hl.on("hyprland.start", function()
    hl.exec_cmd("/usr/local/bin/hyprgreet --greeter; hyprctl dispatch exit")
end)
