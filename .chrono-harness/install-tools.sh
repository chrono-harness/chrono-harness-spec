#!/bin/sh
exec mise -C .chrono-harness/installer exec http:chrono-mise-install -- chrono-mise-install install-mise --host-root ../.. --request .chrono-harness/installer/request.json
