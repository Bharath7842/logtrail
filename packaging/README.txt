logtrail, ready to run without Docker

Windows:        double-click start.bat
macOS, Linux:   ./start.sh

Then open http://localhost:8080 and sign in as admin / logtrail-admin.
Change the password under Account before others use it.

Your clusters, projects, users and searches are kept in the "data" folder
next to the program. Keep that folder when you update: unzip the new version
over this one, or copy "data" into the new folder.

To choose your own first admin, set APP_ADMIN_USER and APP_ADMIN_PASSWORD
before the first start. Other settings are listed in the project's README.
