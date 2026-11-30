# GPS and the dead zone

Settings > Webserver (in the Android app: Location) has two cards for a
receiver that moves, or one whose owner does not want its address on a map.

## GPS

The receiver's location (the one under "Location" above it) follows a GPS:

| Source | What it reads |
| --- | --- |
| USB GPS (NMEA) | a GPS on a serial port: `/dev/ttyACM0`, `/dev/ttyUSB0`, `COM3`; empty (Linux, macOS): the first one found (`/dev/serial/by-id/*` with u-blox, GNSS or GPS in its name, then `ttyACM0`, `ttyUSB0`); Windows needs its COM port. Most send at 9600 or 4800 baud. `$GPRMC`/`$GNRMC` with status A and `$GPGGA`/`$GNGGA` with a fix are taken, sentences with a wrong checksum are not. |
| gpsd | gpsd's JSON (`?WATCH`), `127.0.0.1:2947` unless set otherwise; a TPV of mode 2 or 3. |
| The phone's GPS | only in the Android app: the app sends the phone's fixes (`docs/android.md`). |

- A fix less than 25 m from the location set does not move it (a receiver
  standing still wanders by that much).
- The listeners, the TII distances and the server map get the new location
  at most every 15 s; the settings file at most every minute.
- The state (connecting, waiting for a fix, the position and its accuracy)
  is shown under the source. A port or gpsd that goes away is tried again
  every 5 s.
- Docker: a USB GPS needs `--device /dev/ttyACM0` (or the one it is).

## Dead zone

A circle (centre and radius, 100 m to 100 km) in which others do not see
where the receiver is:

- **No position**: others see none; the server map gets none (the entry
  waits until the receiver leaves the zone).
- **A made-up point in the zone**: others see one point inside the circle,
  always the same (chosen once, `deadZone.seed`), so that it cannot be
  averaged out of many looks. It lies between 30 and 95 % of the radius
  from the centre, never near it.

"Others" are everything but the admins: the listeners' page (location,
TII distances and bearings), the public status, the server map, the band
scan's distances and the reports of new multiplexes. The admins see the
real position and real TII distances.

Outside the circle the real position is shown, as without a zone. For a
receiver at home and on the road: the zone around home, the GPS on.
