@echo off
title BeamMNG.Mods
cd /d "%~dp0"
start "" "http://127.0.0.1:47821"
node src/server.js
pause
