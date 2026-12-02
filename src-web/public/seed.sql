-- Selekt demo database seed
-- Realistic e-commerce schema with enough data to look good in screenshots

CREATE TABLE customers (
    id SERIAL PRIMARY KEY,
    name VARCHAR(100) NOT NULL,
    email VARCHAR(150) UNIQUE NOT NULL,
    plan VARCHAR(20) DEFAULT 'free' CHECK (plan IN ('free', 'pro', 'enterprise')),
    company VARCHAR(120),
    country VARCHAR(60),
    created_at TIMESTAMP DEFAULT now(),
    last_login TIMESTAMP
);

CREATE TABLE products (
    id SERIAL PRIMARY KEY,
    name VARCHAR(150) NOT NULL,
    sku VARCHAR(30) UNIQUE NOT NULL,
    category VARCHAR(60) NOT NULL,
    price NUMERIC(10,2) NOT NULL,
    stock INTEGER DEFAULT 0,
    active BOOLEAN DEFAULT true,
    created_at TIMESTAMP DEFAULT now()
);

CREATE TABLE orders (
    id SERIAL PRIMARY KEY,
    customer_id INTEGER NOT NULL REFERENCES customers(id),
    status VARCHAR(20) DEFAULT 'pending' CHECK (status IN ('pending', 'confirmed', 'shipped', 'delivered', 'cancelled')),
    total NUMERIC(10,2) NOT NULL,
    notes TEXT,
    created_at TIMESTAMP DEFAULT now(),
    shipped_at TIMESTAMP
);

CREATE TABLE order_items (
    id SERIAL PRIMARY KEY,
    order_id INTEGER NOT NULL REFERENCES orders(id) ON DELETE CASCADE,
    product_id INTEGER NOT NULL REFERENCES products(id),
    quantity INTEGER NOT NULL DEFAULT 1,
    unit_price NUMERIC(10,2) NOT NULL
);

CREATE TABLE events (
    id SERIAL PRIMARY KEY,
    customer_id INTEGER REFERENCES customers(id),
    event_type VARCHAR(40) NOT NULL,
    metadata JSONB,
    created_at TIMESTAMP DEFAULT now()
);

CREATE INDEX idx_orders_customer ON orders(customer_id);
CREATE INDEX idx_orders_status ON orders(status);
CREATE INDEX idx_order_items_order ON order_items(order_id);
CREATE INDEX idx_events_customer ON events(customer_id);
CREATE INDEX idx_events_type ON events(event_type);

-- Customers
INSERT INTO customers (name, email, plan, company, country, created_at, last_login) VALUES
('Alice Nakamura',   'alice@synthwave.io',      'enterprise', 'Synthwave Labs',     'United States',   '2024-09-12 10:30:00', '2026-04-29 14:22:00'),
('Ben Torres',       'ben.torres@hypermail.co',  'pro',        'Hypermail',          'United States',   '2024-11-03 09:15:00', '2026-04-28 09:44:00'),
('Clara Engström',   'clara@nordicstack.dev',    'pro',        'Nordic Stack',       'Sweden',          '2025-01-20 14:00:00', '2026-04-27 18:33:00'),
('David Okonkwo',    'david@axondata.com',       'enterprise', 'Axon Data',          'Nigeria',         '2025-02-14 08:45:00', '2026-04-29 11:05:00'),
('Elena Vasquez',    'elena@cloudpeak.io',       'free',       NULL,                 'Spain',           '2025-03-01 16:20:00', '2026-04-20 07:12:00'),
('Finn Johansson',   'finn@nordicstack.dev',     'pro',        'Nordic Stack',       'Norway',          '2025-03-18 11:30:00', '2026-04-26 15:48:00'),
('Grace Liu',        'grace.liu@tensor.ai',      'enterprise', 'Tensor AI',          'United States',   '2025-04-02 09:00:00', '2026-04-29 16:30:00'),
('Hassan Demir',     'hassan@paystream.co',      'pro',        'PayStream',          'Germany',         '2025-05-10 13:45:00', '2026-04-25 10:22:00'),
('Isla Martinez',    'isla@greenlane.org',        'free',       'Greenlane Nonprofit','Mexico',          '2025-06-22 10:10:00', '2026-04-18 12:00:00'),
('James Whitfield',  'james@whitfield.dev',      'free',       NULL,                 'United Kingdom',  '2025-07-08 15:30:00', '2026-04-24 08:55:00'),
('Keiko Tanaka',     'keiko@synthwave.io',       'enterprise', 'Synthwave Labs',     'Japan',           '2025-08-01 07:20:00', '2026-04-29 13:10:00'),
('Liam O''Brien',    'liam@codeforge.io',        'pro',        'CodeForge',          'Ireland',         '2025-09-15 12:00:00', '2026-04-28 17:40:00'),
('Maya Patel',       'maya@axondata.com',        'enterprise', 'Axon Data',          'United Kingdom',  '2025-10-03 08:30:00', '2026-04-29 09:15:00'),
('Noah Kim',         'noah.kim@stackwise.co',    'pro',        'Stackwise',          'South Korea',     '2025-11-20 14:50:00', '2026-04-27 11:30:00'),
('Olivia Chen',      'olivia@tensor.ai',         'enterprise', 'Tensor AI',          'Canada',          '2025-12-05 10:00:00', '2026-04-29 15:45:00'),
('Priya Sharma',     'priya@cloudpeak.io',       'free',       NULL,                 'India',           '2026-01-12 09:30:00', '2026-04-22 14:20:00'),
('Quinn Harper',     'quinn@codeforge.io',       'pro',        'CodeForge',          'Australia',       '2026-02-01 11:15:00', '2026-04-28 16:05:00'),
('Rosa Fernández',   'rosa@greenlane.org',       'free',       'Greenlane Nonprofit','Spain',           '2026-02-28 13:40:00', '2026-04-19 10:30:00'),
('Sam Njoku',        'sam@paystream.co',         'pro',        'PayStream',          'Nigeria',         '2026-03-10 08:00:00', '2026-04-27 09:50:00'),
('Tara Williams',    'tara@whitfield.dev',       'free',       NULL,                 'Canada',          '2026-04-01 16:00:00', '2026-04-23 13:15:00');

-- Products
INSERT INTO products (name, sku, category, price, stock, active) VALUES
('Nebula Pro Keyboard',     'KB-NEB-001',  'Peripherals',    189.00,  42, true),
('Flux Monitor 27"',        'MON-FLX-027', 'Displays',       549.00,  18, true),
('Arc Standing Desk',       'DSK-ARC-001', 'Furniture',       899.00,   7, true),
('Prism Webcam 4K',         'CAM-PRS-4K',  'Peripherals',     79.00,  65, true),
('Echo Noise-Cancel Buds',  'AUD-ECH-001', 'Audio',          129.00,  93, true),
('Slate Mousepad XL',       'PAD-SLT-XL',  'Accessories',     34.00, 150, true),
('Bolt USB-C Hub',          'HUB-BLT-001', 'Accessories',     59.00,  80, true),
('Drift Ergonomic Chair',   'CHR-DRF-001', 'Furniture',      1249.00,   4, true),
('Pixel Mechanical Numpad', 'NUM-PXL-001', 'Peripherals',     49.00,  37, true),
('Opal Desk Lamp',          'LMP-OPL-001', 'Lighting',        89.00,  55, true),
('Zenith Laptop Stand',     'STD-ZEN-001', 'Accessories',     69.00,  44, true),
('Wave Deskmat',            'MAT-WAV-001', 'Accessories',     29.00, 120, true),
('Core SSD 2TB',            'SSD-COR-2TB', 'Storage',        179.00,  31, true),
('Helix Vertical Mouse',    'MOU-HLX-001', 'Peripherals',     64.00,  58, true),
('Aura Monitor Light Bar',  'LGT-AUR-001', 'Lighting',        54.00,  72, true);

-- Orders (spread across statuses and dates)
INSERT INTO orders (customer_id, status, total, notes, created_at, shipped_at) VALUES
(1,  'delivered',  738.00, NULL,                          '2025-10-05 11:00:00', '2025-10-08 09:00:00'),
(2,  'delivered',  189.00, 'Gift wrap requested',         '2025-11-12 14:30:00', '2025-11-15 10:00:00'),
(3,  'delivered',  628.00, NULL,                          '2025-12-01 09:45:00', '2025-12-04 11:30:00'),
(4,  'delivered', 1438.00, 'Enterprise PO #4401',         '2026-01-10 08:00:00', '2026-01-14 09:00:00'),
(7,  'delivered',  337.00, NULL,                          '2026-01-22 15:20:00', '2026-01-25 10:00:00'),
(1,  'shipped',   258.00, NULL,                          '2026-03-05 10:00:00', '2026-03-07 14:00:00'),
(5,  'shipped',    79.00, NULL,                          '2026-03-18 12:30:00', '2026-03-20 08:00:00'),
(8,  'shipped',   248.00, NULL,                          '2026-04-01 09:15:00', '2026-04-03 11:00:00'),
(11, 'confirmed', 549.00, 'Second monitor for home',     '2026-04-15 16:00:00', NULL),
(13, 'confirmed', 899.00, 'Enterprise PO #4455',         '2026-04-20 08:30:00', NULL),
(14, 'confirmed', 218.00, NULL,                          '2026-04-22 11:00:00', NULL),
(6,  'pending',   163.00, NULL,                          '2026-04-26 14:45:00', NULL),
(12, 'pending',   298.00, 'Rush delivery if possible',   '2026-04-27 09:00:00', NULL),
(15, 'pending',  1348.00, NULL,                          '2026-04-28 10:30:00', NULL),
(2,  'pending',    93.00, NULL,                          '2026-04-29 08:00:00', NULL),
(19, 'cancelled', 189.00, 'Customer changed mind',       '2026-04-10 13:00:00', NULL),
(9,  'cancelled',  69.00, 'Out of stock at time',        '2026-03-25 10:00:00', NULL);

-- Order items
INSERT INTO order_items (order_id, product_id, quantity, unit_price) VALUES
(1, 1, 1, 189.00), (1, 2, 1, 549.00),
(2, 1, 1, 189.00),
(3, 2, 1, 549.00), (3, 4, 1, 79.00),
(4, 1, 1, 189.00), (4, 8, 1, 1249.00),
(5, 5, 1, 129.00), (5, 7, 1, 59.00), (5, 9, 1, 49.00), (5, 6, 1, 34.00), (5, 15, 1, 54.00),
(6, 1, 1, 189.00), (6, 11, 1, 69.00),
(7, 4, 1, 79.00),
(8, 5, 1, 129.00), (8, 7, 1, 59.00), (8, 12, 1, 29.00), (8, 6, 1, 34.00),
(9, 2, 1, 549.00),
(10, 3, 1, 899.00),
(11, 1, 1, 189.00), (11, 12, 1, 29.00),
(12, 10, 1, 89.00), (12, 15, 1, 54.00), (12, 12, 1, 20.00),
(13, 13, 1, 179.00), (13, 7, 1, 59.00), (13, 12, 1, 29.00), (13, 6, 1, 34.00),
(14, 8, 1, 1249.00), (14, 10, 1, 89.00), (14, 12, 1, 10.00),
(15, 14, 1, 64.00), (15, 12, 1, 29.00),
(16, 1, 1, 189.00),
(17, 11, 1, 69.00);

-- A year of order history (May 2025 to April 2026) with growing volume, for reports.
-- Seeded, so every rebuild gets the same rows. Customers 16, 17, 18, and 20 keep zero orders.
SELECT setseed(0.7);

INSERT INTO orders (customer_id, status, total, created_at, shipped_at)
SELECT
    (SELECT id FROM customers c WHERE c.created_at < o.d AND c.id NOT IN (16, 17, 18, 20) ORDER BY random() LIMIT 1),
    CASE WHEN o.r < 0.06 THEN 'cancelled' WHEN o.d < '2026-04-10' THEN 'delivered' ELSE 'shipped' END,
    0,
    o.d,
    CASE WHEN o.r >= 0.06 THEN o.d + interval '2 days' END
FROM (
    SELECT timestamp '2025-05-01 09:00' + make_interval(months => m, days => (random() * 27)::int, hours => (random() * 9)::int) AS d,
           random() AS r
    FROM generate_series(0, 11) AS m, generate_series(1, 6 + m) AS n
) o
ORDER BY o.d;

INSERT INTO order_items (order_id, product_id, quantity, unit_price)
SELECT o.id, p.id, CASE WHEN random() < 0.15 THEN 2 ELSE 1 END, p.price
FROM orders o
CROSS JOIN LATERAL (SELECT id, price FROM products WHERE o.id > 0 ORDER BY random() LIMIT 1 + o.id % 3) p
WHERE o.total = 0;

UPDATE orders o SET total = i.total
FROM (SELECT order_id, SUM(quantity * unit_price) AS total FROM order_items GROUP BY order_id) i
WHERE i.order_id = o.id AND o.total = 0;

-- Events
INSERT INTO events (customer_id, event_type, metadata, created_at) VALUES
(1,  'page_view',    '{"page": "/pricing", "source": "google"}',           '2026-04-29 14:00:00'),
(1,  'feature_used', '{"feature": "ai_assistant", "queries_run": 3}',      '2026-04-29 14:15:00'),
(2,  'page_view',    '{"page": "/dashboard", "source": "direct"}',         '2026-04-28 09:30:00'),
(4,  'subscription_changed', '{"from": "pro", "to": "enterprise"}',        '2026-04-25 10:00:00'),
(7,  'feature_used', '{"feature": "inline_edit", "rows_modified": 12}',    '2026-04-29 16:20:00'),
(7,  'export',       '{"format": "csv", "rows": 5420}',                    '2026-04-29 16:35:00'),
(11, 'page_view',    '{"page": "/settings", "source": "internal"}',        '2026-04-29 13:00:00'),
(13, 'feature_used', '{"feature": "query_history", "queries_saved": 5}',   '2026-04-29 09:10:00'),
(15, 'page_view',    '{"page": "/docs/api", "source": "slack"}',           '2026-04-29 15:30:00'),
(3,  'feature_used', '{"feature": "natural_language_filter", "table": "orders"}', '2026-04-27 18:20:00');

-- A view
CREATE VIEW order_summary AS
SELECT
    c.name AS customer,
    c.email,
    c.plan,
    COUNT(o.id) AS order_count,
    COALESCE(SUM(o.total), 0) AS lifetime_value,
    MAX(o.created_at) AS last_order
FROM customers c
LEFT JOIN orders o ON o.customer_id = c.id AND o.status != 'cancelled'
GROUP BY c.id, c.name, c.email, c.plan;

-- A function
CREATE OR REPLACE FUNCTION customer_revenue(cust_id INTEGER)
RETURNS NUMERIC AS $$
    SELECT COALESCE(SUM(total), 0)
    FROM orders
    WHERE customer_id = cust_id AND status != 'cancelled';
$$ LANGUAGE sql STABLE;

-- A materialized view
CREATE MATERIALIZED VIEW monthly_revenue AS
SELECT
    date_trunc('month', created_at)::date AS month,
    COUNT(*) AS orders,
    SUM(total) AS revenue
FROM orders
WHERE status != 'cancelled'
GROUP BY 1
ORDER BY 1;
