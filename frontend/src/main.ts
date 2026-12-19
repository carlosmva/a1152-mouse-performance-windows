import { bootstrapApplication } from '@angular/platform-browser';
import { AppComponent } from './app/app.component';
import { applyAccent, readAccent } from './app/accent';

applyAccent(readAccent());

bootstrapApplication(AppComponent).catch((error: unknown) => console.error(error));
