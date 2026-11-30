<?php

namespace Aitrol\Ambulatorio\Domain;

final class AntecedentesClinicos
{
    public const CATEGORIAS = [
        'patologicos' => 'Patológicos',
        'familiares' => 'Familiares',
        'quirurgicos' => 'Quirúrgicos',
        'ginecologicos' => 'Ginecológicos',
        'pediatricos' => 'Pediátricos',
        'farmacologicos' => 'Farmacológicos',
        'clinicos' => 'Clínicos',
        'traumatologicos' => 'Traumatológicos',
        'otros' => 'Otros antecedentes',
        'habitos' => 'Hábitos',
        'observaciones_generales' => 'Observaciones generales',
        'observaciones_administrativas' => 'Observaciones administrativas',
    ];

    public const PARENTESCOS = [
        'Padre', 'Madre', 'Hermano', 'Hermana', 'Hijo', 'Hija', 'Abuelo paterno', 'Abuela paterna',
        'Abuelo materno', 'Abuela materna', 'Tío', 'Tía', 'Medio hermano', 'Media hermana',
        'Primo/a', 'Sobrino/a', 'Nieto/a', 'Otro familiar',
    ];

    public const PARENTESCOS_ANTERIORES = ['Hermano/a', 'Hijo/a', 'Tío/a'];

    public const SITUACIONES_FAMILIARES = [
        'actual' => 'La tiene actualmente',
        'pasada' => 'La tuvo',
        'desconocida' => 'Se desconoce',
    ];

    public const CATEGORIAS_CIE10 = ['patologicos', 'familiares'];

    /** Opciones agrupadas de los catálogos de antecedentes de IECED. */
    public const CATALOGOS = [
        'patologicos' => [
            'Cardiovasculares y metabólicos' => [
                ['nombre' => 'Hipertensión arterial'],
                ['nombre' => 'Diabetes mellitus tipo 1'],
                ['nombre' => 'Diabetes mellitus tipo 2'],
                ['nombre' => 'Dislipidemia'],
                ['nombre' => 'Obesidad'],
                ['nombre' => 'Cardiopatía isquémica o enfermedad coronaria'],
                ['nombre' => 'Infarto de miocardio previo'],
                ['nombre' => 'Insuficiencia cardíaca'],
                ['nombre' => 'Arritmia cardíaca'],
                ['nombre' => 'Accidente cerebrovascular previo'],
            ],
            'Respiratorios' => [
                ['nombre' => 'Asma bronquial'],
                ['nombre' => 'Enfermedad pulmonar obstructiva crónica (EPOC)'],
                ['nombre' => 'Apnea obstructiva del sueño'],
            ],
            'Renales, hepáticos y digestivos' => [
                ['nombre' => 'Enfermedad renal crónica'],
                ['nombre' => 'Litiasis renal'],
                ['nombre' => 'Hepatopatía crónica o cirrosis'],
                ['nombre' => 'Hepatitis B'],
                ['nombre' => 'Hepatitis C'],
                ['nombre' => 'Colelitiasis o cálculos biliares'],
                ['nombre' => 'Gastritis o enfermedad ulcerosa péptica'],
            ],
            'Endocrinos, neurológicos y hematológicos' => [
                ['nombre' => 'Hipotiroidismo'],
                ['nombre' => 'Hipertiroidismo'],
                ['nombre' => 'Epilepsia'],
                ['nombre' => 'Anemia'],
            ],
            'Infecciosos y otros relevantes' => [
                ['nombre' => 'Tuberculosis'],
                ['nombre' => 'VIH'],
                ['nombre' => 'Cáncer', 'requiere_detalle' => true, 'detalle' => 'Especifique el tipo de cáncer'],
                ['nombre' => 'Enfermedad autoinmune', 'requiere_detalle' => true, 'detalle' => 'Especifique la enfermedad autoinmune'],
            ],
        ],
        'familiares' => [
            'Cardiovasculares y metabólicos' => [
                ['nombre' => 'Hipertensión arterial'],
                ['nombre' => 'Diabetes mellitus'],
                ['nombre' => 'Cardiopatía isquémica o enfermedad coronaria'],
                ['nombre' => 'Infarto de miocardio'],
                ['nombre' => 'Accidente cerebrovascular'],
                ['nombre' => 'Insuficiencia cardíaca'],
                ['nombre' => 'Dislipidemia'],
                ['nombre' => 'Obesidad'],
            ],
            'Oncológicos' => [
                ['nombre' => 'Cáncer de mama'],
                ['nombre' => 'Cáncer de colon o recto'],
                ['nombre' => 'Cáncer de próstata'],
                ['nombre' => 'Cáncer de estómago'],
                ['nombre' => 'Cáncer de útero o cuello uterino'],
                ['nombre' => 'Cáncer de pulmón'],
                ['nombre' => 'Otro tipo de cáncer', 'requiere_detalle' => true, 'detalle' => 'Especifique el tipo de cáncer'],
            ],
            'Renales, respiratorios y endocrinos' => [
                ['nombre' => 'Enfermedad renal crónica'],
                ['nombre' => 'Asma bronquial'],
                ['nombre' => 'Enfermedad tiroidea'],
                ['nombre' => 'Enfermedad autoinmune', 'requiere_detalle' => true, 'detalle' => 'Especifique la enfermedad autoinmune'],
            ],
            'Neurológicos, hematológicos y otros' => [
                ['nombre' => 'Epilepsia'],
                ['nombre' => 'Alzhéimer o demencia'],
                ['nombre' => 'Enfermedad psiquiátrica', 'requiere_detalle' => true, 'detalle' => 'Especifique la enfermedad psiquiátrica'],
                ['nombre' => 'Trombosis o trastorno de coagulación'],
                ['nombre' => 'Enfermedad hereditaria', 'requiere_detalle' => true, 'detalle' => 'Especifique la enfermedad hereditaria'],
            ],
        ],
        'quirurgicos' => [
            'Abdominales y digestivos' => [
                ['nombre' => 'Apendicectomía'],
                ['nombre' => 'Colecistectomía'],
                ['nombre' => 'Hernioplastia'],
                ['nombre' => 'Cirugía gástrica o intestinal'],
                ['nombre' => 'Cirugía bariátrica'],
                ['nombre' => 'Cirugía de hemorroides'],
            ],
            'Ginecológicos y urológicos' => [
                ['nombre' => 'Cesárea'],
                ['nombre' => 'Histerectomía'],
                ['nombre' => 'Ooforectomía'],
                ['nombre' => 'Ligadura de trompas'],
                ['nombre' => 'Prostatectomía'],
                ['nombre' => 'Nefrectomía'],
                ['nombre' => 'Cirugía de cálculos renales'],
            ],
            'Traumatológicos y ortopédicos' => [
                ['nombre' => 'Osteosíntesis por fractura'],
                ['nombre' => 'Artroscopia'],
                ['nombre' => 'Reemplazo articular o prótesis'],
                ['nombre' => 'Cirugía de columna'],
                ['nombre' => 'Amputación'],
            ],
            'Cardiovasculares, tórax y cabeza' => [
                ['nombre' => 'Angioplastia o colocación de stent'],
                ['nombre' => 'Cirugía de bypass coronario'],
                ['nombre' => 'Implante de marcapasos'],
                ['nombre' => 'Cirugía pulmonar'],
                ['nombre' => 'Tiroidectomía'],
                ['nombre' => 'Amigdalectomía'],
                ['nombre' => 'Cirugía de catarata'],
            ],
            'Oncológicos y otros' => [
                ['nombre' => 'Mastectomía'],
                ['nombre' => 'Resección de tumor', 'requiere_detalle' => true, 'detalle' => 'Especifique el tumor o la región intervenida'],
                ['nombre' => 'Trasplante', 'requiere_detalle' => true, 'detalle' => 'Especifique el órgano trasplantado'],
                ['nombre' => 'Otra cirugía', 'requiere_detalle' => true, 'detalle' => 'Especifique la cirugía realizada'],
            ],
        ],
        'ginecologicos' => ['Historia ginecoobstétrica' => [
            ['nombre' => 'Gestaciones, partos, cesáreas y abortos', 'detalle' => 'Indica el número y las observaciones'],
            ['nombre' => 'Menarquia o menopausia', 'detalle' => 'Indica edad o fecha aproximada'],
            ['nombre' => 'Anticoncepción'],
        ]],
        'pediatricos' => ['Nacimiento y desarrollo' => [
            ['nombre' => 'Prematuridad'], ['nombre' => 'Complicaciones neonatales'], ['nombre' => 'Alteraciones del desarrollo'],
            ['nombre' => 'Vacunación'],
        ]],
        'farmacologicos' => ['Tratamientos y exposiciones' => [
            ['nombre' => 'Medicamentos habituales'], ['nombre' => 'Corticoides'], ['nombre' => 'Anticoagulantes'],
            ['nombre' => 'Anticonceptivos o terapia hormonal'],
        ]],
        'clinicos' => ['Infecciones y otros eventos' => [
            ['nombre' => 'Neumonía'], ['nombre' => 'Tuberculosis'], ['nombre' => 'Dengue con signos de alarma'], ['nombre' => 'Hepatitis'],
        ]],
        'traumatologicos' => ['Lesiones' => [
            ['nombre' => 'Fractura'], ['nombre' => 'Quemadura'], ['nombre' => 'Amputación'], ['nombre' => 'Caída de altura'],
            ['nombre' => 'Lesión deportiva'],
        ]],
        'otros' => ['Otros antecedentes' => [
            ['nombre' => 'Antecedente psiquiátrico'], ['nombre' => 'Transfusiones'],
        ]],
        'habitos' => ['Hábitos' => [
            ['nombre' => 'Tabaco'], ['nombre' => 'Alcohol'], ['nombre' => 'Actividad física'],
        ]],
    ];

    public static function editable(string $estado): bool
    {
        return in_array($estado, ['agendado', 'confirmado', 'espera', 'atencion', 'atendido'], true);
    }
}
