const panel = document.getElementById('swagger-ui');
const statusMessage = document.getElementById('api-status');

if (typeof SwaggerUIBundle === 'function') {
    statusMessage.hidden = true;
    SwaggerUIBundle({
        url: panel.dataset.spec,
        dom_id: '#swagger-ui',
        validatorUrl: null,
        persistAuthorization: false,
        queryConfigEnabled: false,
        ...(panel.dataset.interactivo === 'true' ? {} : { supportedSubmitMethods: [] }),
    });
} else {
    statusMessage.textContent = 'Swagger UI no está disponible. Puedes abrir el contrato OpenAPI JSON.';
}
