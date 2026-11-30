// Swagger UI for the REST API (api-docs.html): the description of this
// server, next to the page (it may be under a path of a proxy).
import SwaggerUI from 'swagger-ui-dist/swagger-ui-es-bundle.js'
import 'swagger-ui-dist/swagger-ui.css'

const base = location.pathname.replace(/[^/]*$/, '')
SwaggerUI({
  url: `${base}api/v1/openapi.json`,
  dom_id: '#swagger',
  deepLinking: true,
  // (no picture from validator.swagger.io: nothing leaves this server)
  validatorUrl: null,
  // the token stays for this tab only
  persistAuthorization: false,
  tryItOutEnabled: true,
})
